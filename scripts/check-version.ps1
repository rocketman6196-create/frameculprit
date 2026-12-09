# Fails when the app's version differs between package.json, src-tauri/Cargo.toml and src-tauri/tauri.conf.json.
# With -Tag (e.g. v1.0.1), also fails when the tag doesn't name that version. CI runs it before every build.

param([string]$Tag)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

$npm = (Get-Content (Join-Path $root 'package.json') -Raw | ConvertFrom-Json).version
$tauri = (Get-Content (Join-Path $root 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json).version
$cargoLine = Select-String -Path (Join-Path $root 'src-tauri\Cargo.toml') -Pattern '^version = "([^"]+)"' | Select-Object -First 1
$cargo = $cargoLine.Matches[0].Groups[1].Value

$versions = [ordered]@{ 'package.json' = $npm; 'src-tauri/Cargo.toml' = $cargo; 'src-tauri/tauri.conf.json' = $tauri }
$distinct = @($versions.Values | Sort-Object -Unique)
if ($distinct.Count -ne 1) {
    $versions.GetEnumerator() | ForEach-Object { Write-Host "  $($_.Key): $($_.Value)" }
    throw 'The version differs between files. Set the same version in all three.'
}
if ($Tag -and $Tag.TrimStart('v') -ne $npm) {
    throw "Tag $Tag doesn't match the app version $npm."
}
Write-Host "Version $npm"
