# Writes src-tauri/gen/THIRD-PARTY-LICENSES.txt: the licence texts of everything the installer ships.
#   - PresentMon, LibreHardwareMonitor's own notices and the .NET runtime (inside the sensor sidecar)
#   - the sidecar's NuGet packages
#   - every Rust crate compiled into frameculprit.exe (normal dependencies for x86_64-pc-windows-msvc)
#   - the npm packages bundled into the UI
# Each crate or package's own licence files are used. When it ships none, the standard text for its licence
# (licenses/<SPDX id>.txt) is used instead. Identical texts are printed once, with every package that uses them.

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$licenses = Join-Path $root 'licenses'
$out = Join-Path $root 'src-tauri\gen\THIRD-PARTY-LICENSES.txt'
$licenseFile = '^(LICEN[CS]E|COPYING|UNLICENSE|NOTICE|THIRD-PARTY-NOTICES)'

# Text -> the packages that use it, in first-seen order.
$texts = [ordered]@{}
function Add-Text([string]$text, [string]$who) {
    $text = $text.Trim()
    if (-not $text) { return }
    if (-not $texts.Contains($text)) { $texts[$text] = [System.Collections.Generic.List[string]]::new() }
    if (-not $texts[$text].Contains($who)) { $texts[$text].Add($who) }
}

# The standard texts for an SPDX expression ("MIT OR Apache-2.0"). For a choice, every option we have is
# included; the user may pick any.
function Add-Spdx([string]$expression, [string]$who, [string]$copyright) {
    $ids = $expression -split '\s+(?:OR|AND)\s+|/|[()]' | ForEach-Object { $_.Trim() } | Where-Object { $_ }
    $found = $false
    foreach ($id in $ids) {
        $file = Join-Path $licenses "$id.txt"
        if (Test-Path $file) {
            $text = Get-Content $file -Raw
            if ($copyright -and $id -in 'MIT', 'BSD-3-Clause') { $text = "$copyright`n`n$text" }
            Add-Text $text $who
            $found = $true
        }
    }
    if (-not $found) { throw "No licence text for '$expression' ($who). Add licenses/<id>.txt." }
}

function Add-Dir([string]$dir, [string]$who, [string]$expression, [string]$copyright) {
    $files = @(Get-ChildItem $dir -File -ErrorAction SilentlyContinue | Where-Object Name -Match $licenseFile)
    if ($files.Count) { foreach ($f in $files) { Add-Text (Get-Content $f.FullName -Raw) $who } }
    else { Add-Spdx $expression $who $copyright }
}

# ---- Bundled programs ----
Add-Text (Get-Content (Join-Path $licenses 'PresentMon-LICENSE.txt') -Raw) 'Intel PresentMon 2.6.0 (presentmon.exe)'
Add-Spdx 'MPL-2.0' 'LibreHardwareMonitorLib 0.9.6' ''
Add-Text (Get-Content (Join-Path $licenses 'LibreHardwareMonitor-THIRD-PARTY-NOTICES.txt') -Raw) 'LibreHardwareMonitorLib 0.9.6 (third-party parts)'

$dotnet = Split-Path -Parent (Get-Command dotnet).Source
foreach ($f in 'LICENSE.txt', 'ThirdPartyNotices.txt') {
    Add-Text (Get-Content (Join-Path $dotnet $f) -Raw) '.NET runtime (inside frameculprit-sensors.exe)'
}

# ---- NuGet packages of the sensor sidecar ----
$assets = Get-Content (Join-Path $root 'sensors\FrameCulprit.Sensors\obj\project.assets.json') -Raw | ConvertFrom-Json
$nuget = $assets.project.restore.packagesPath
$packages = $assets.targets.PSObject.Properties | ForEach-Object { $_.Value.PSObject.Properties } |
    Where-Object { $_.Value.type -eq 'package' } | ForEach-Object { $_.Name } | Sort-Object -Unique
foreach ($p in $packages) {
    $name, $version = $p -split '/'
    # Native serial-port shims for other operating systems are never published for win-x64.
    if ($name -like 'runtime.*') { continue }
    $dir = Join-Path $nuget ("$name/$version".ToLowerInvariant())
    [xml]$spec = Get-Content (Get-ChildItem $dir -Filter *.nuspec | Select-Object -First 1).FullName
    $meta = $spec.package.metadata
    $expression = if ($meta.license.type -eq 'expression') { $meta.license.'#text' } else { 'MIT' }
    Add-Dir $dir "$name $version (NuGet)" $expression "Copyright (c) $($meta.authors)"
}

# ---- Rust crates ----
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }
Push-Location (Join-Path $root 'src-tauri')
try { $meta = & $cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json }
finally { Pop-Location }
if ($LASTEXITCODE) { throw "cargo metadata failed ($LASTEXITCODE)" }
$byId = @{}; foreach ($p in $meta.packages) { $byId[$p.id] = $p }
$nodes = @{}; foreach ($n in $meta.resolve.nodes) { $nodes[$n.id] = $n }
$app = ($meta.packages | Where-Object name -eq 'frameculprit').id
if (-not $app) { throw "The app's package wasn't found in cargo metadata, so no Rust licences would be listed." }
$seen = [System.Collections.Generic.HashSet[string]]::new()
$queue = [System.Collections.Generic.Queue[string]]::new(); $queue.Enqueue($app)
while ($queue.Count) {
    $id = $queue.Dequeue()
    if (-not $seen.Add($id)) { continue }
    foreach ($d in $nodes[$id].deps) {
        if ($d.dep_kinds | Where-Object { $null -eq $_.kind }) { $queue.Enqueue($d.pkg) }
    }
}
$crates = $seen | ForEach-Object { $byId[$_] } | Where-Object { $_.source } | Sort-Object name, version
foreach ($c in $crates) {
    $copyright = if ($c.authors) { "Copyright (c) $($c.authors -join ', ')" } else { '' }
    Add-Dir (Split-Path -Parent $c.manifest_path) "$($c.name) $($c.version) (Rust crate)" $c.license $copyright
}

# ---- npm packages bundled into the UI ----
Push-Location $root
try { $npm = pnpm licenses list --prod --json | Out-String | ConvertFrom-Json }
finally { Pop-Location }
foreach ($group in $npm.PSObject.Properties) {
    foreach ($p in $group.Value) {
        for ($i = 0; $i -lt $p.versions.Count; $i++) {
            Add-Dir $p.paths[$i] "$($p.name) $($p.versions[$i]) (npm)" $p.license "Copyright (c) $($p.author)"
        }
    }
}

# ---- Write ----
$sb = [System.Text.StringBuilder]::new()
[void]$sb.AppendLine('FrameCulprit third-party licences')
[void]$sb.AppendLine('================================')
[void]$sb.AppendLine()
[void]$sb.AppendLine((Get-Content (Join-Path $root 'THIRD-PARTY-NOTICES.md') -Raw).Trim())
foreach ($entry in $texts.GetEnumerator()) {
    [void]$sb.AppendLine()
    [void]$sb.AppendLine(('-' * 78))
    [void]$sb.AppendLine('Used by: ' + ($entry.Value -join ', '))
    [void]$sb.AppendLine(('-' * 78))
    [void]$sb.AppendLine()
    [void]$sb.AppendLine($entry.Key)
}
New-Item -ItemType Directory -Force (Split-Path -Parent $out) | Out-Null
[System.IO.File]::WriteAllText($out, $sb.ToString().Replace("`r`n", "`n").Replace("`n", "`r`n"), [System.Text.UTF8Encoding]::new($false))
Write-Host ("licences: {0} packages, {1} distinct texts -> {2}" -f ($texts.Values | ForEach-Object { $_ } | Sort-Object -Unique).Count, $texts.Count, $out)
