# Prepares a release from a finished signed build (`pnpm tauri build --config src-tauri/tauri.release.conf.json`
# with TAURI_SIGNING_PRIVATE_KEY set) and, unless -DryRun, publishes it to the public releases repository.
#
# Writes to <out> (default src-tauri/target/release-upload):
#   FrameCulprit_<version>_x64-setup.exe      the installer the updater downloads
#   FrameCulprit_<version>_x64-setup.exe.sig  its updater signature
#   FrameCulprit-setup.exe                    the same installer under a name that never changes (the website links it)
#   latest.json                             what the installed app's updater reads
#   notes.md                                release notes: the CHANGELOG section, SHA-256 and a SmartScreen note
#
# Versions with a pre-release part (1.1.0-beta.1) are published as pre-releases, which the updater never offers:
# it reads releases/latest/, and GitHub's "latest" skips pre-releases.

param(
    [string]$Repo = 'rocketman6196-create/frameculprit',
    [string]$Out,
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$version = (Get-Content (Join-Path $root 'package.json') -Raw | ConvertFrom-Json).version
$tag = "v$version"
$prerelease = $version.Contains('-')

$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'src-tauri\target' }
$bundle = Join-Path $targetDir 'release\bundle\nsis'
$installerName = "FrameCulprit_${version}_x64-setup.exe"
$installer = Join-Path $bundle $installerName
$signature = "$installer.sig"
foreach ($f in $installer, $signature) {
    if (-not (Test-Path $f)) { throw "Missing $f. Build with: pnpm tauri build --config src-tauri/tauri.release.conf.json (and the signing key set)." }
}

# ---- Release notes from CHANGELOG.md ("## 1.0.0 - 2026-10-18" up to the next "## ") ----
# Windows PowerShell reads a file without a byte-order mark as ANSI, which garbles anything outside ASCII.
$changelog = Get-Content (Join-Path $root 'CHANGELOG.md') -Raw -Encoding UTF8
$pattern = "(?ms)^## \[?$([regex]::Escape($version))\]?[^\r\n]*\r?\n(.*?)(?=^## |\z)"
$m = [regex]::Match($changelog, $pattern)
if (-not $m.Success -or -not $m.Groups[1].Value.Trim()) { throw "CHANGELOG.md has no section for $version." }
$changes = $m.Groups[1].Value.Trim()

if (-not $Out) { $Out = Join-Path $targetDir 'release-upload' }
if (Test-Path $Out) { Remove-Item $Out -Recurse -Force }
New-Item -ItemType Directory $Out | Out-Null
Copy-Item $installer, $signature $Out
Copy-Item $installer (Join-Path $Out 'FrameCulprit-setup.exe')

$sha = (Get-FileHash $installer -Algorithm SHA256).Hash.ToLowerInvariant()
$sizeMb = [math]::Round((Get-Item $installer).Length / 1MB, 1)

$notes = @"
$changes

---

**Download:** ``$installerName`` ($sizeMb MB, Windows 10/11 x64). Already installed? FrameCulprit updates itself; look for
**Restart to update**.

**SHA-256:** ``$sha``

The installer isn't code-signed yet, so Windows SmartScreen may say "Windows protected your PC". Click
**More info**, then **Run anyway**. You can check the file against the SHA-256 above with
``Get-FileHash .\$installerName``.
"@
$utf8 = [Text.UTF8Encoding]::new($false)
[IO.File]::WriteAllText((Join-Path $Out 'notes.md'), $notes, $utf8)

# ---- latest.json for the updater ----
$url = "https://github.com/$Repo/releases/download/$tag/$installerName"
$platform = [ordered]@{ signature = (Get-Content $signature -Raw).Trim(); url = $url }
$latest = [ordered]@{
    version   = $version
    notes     = $changes
    pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = [ordered]@{ 'windows-x86_64' = $platform; 'windows-x86_64-nsis' = $platform }
}
# UTF-8 without a byte-order mark: the updater's JSON parser rejects one.
[IO.File]::WriteAllText((Join-Path $Out 'latest.json'), ($latest | ConvertTo-Json -Depth 5), $utf8)

Write-Host "Release $tag prepared in $Out (SHA-256 $sha)"
Get-ChildItem $Out | ForEach-Object { Write-Host "  $($_.Name)  $([math]::Round($_.Length / 1KB)) KB" }

if ($DryRun) {
    Write-Host 'Dry run: nothing published.'
    exit 0
}

# ---- Publish (needs GH_TOKEN with write access to the releases repository) ----
$files = @($installerName, "$installerName.sig", 'FrameCulprit-setup.exe', 'latest.json') | ForEach-Object { Join-Path $Out $_ }
$ghArgs = @('release', 'create', $tag, '--repo', $Repo, '--title', "FrameCulprit $version", '--notes-file', (Join-Path $Out 'notes.md'))
if ($prerelease) { $ghArgs += '--prerelease' } else { $ghArgs += '--latest' }
gh @ghArgs @files
if ($LASTEXITCODE -ne 0) { throw "gh release create failed ($LASTEXITCODE)" }
Write-Host "Published https://github.com/$Repo/releases/tag/$tag"
