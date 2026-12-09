# Publishes the .NET sensor sidecar as a self-contained single-file exe and places it where Tauri's
# `externalBin` expects it (with the Rust target triple in the file name).
# Skips the publish when the exe is newer than every source file; pass -Force to rebuild anyway.

param([switch]$Force)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

# Frame timing: pinned, verified PresentMon download.
& (Join-Path $PSScriptRoot 'fetch-presentmon.ps1')
if ($LASTEXITCODE -and $LASTEXITCODE -ne 0) { throw "fetch-presentmon failed ($LASTEXITCODE)" }
# The licence file is a bundled resource, so even a development build needs it. Release builds regenerate it.
if (-not (Test-Path (Join-Path $root 'src-tauri\gen\THIRD-PARTY-LICENSES.txt'))) { & (Join-Path $PSScriptRoot 'collect-licenses.ps1') }
$project = Join-Path $root 'sensors\FrameCulprit.Sensors'
$binDir = Join-Path $root 'src-tauri\binaries'
$target = Join-Path $binDir 'frameculprit-sensors-x86_64-pc-windows-msvc.exe'

$sources = Get-ChildItem $project -Recurse -File -Include *.cs, *.csproj |
    Where-Object { $_.FullName -notmatch '\\(bin|obj)\\' }
$newestSource = ($sources | Measure-Object -Property LastWriteTimeUtc -Maximum).Maximum

if (-not $Force -and (Test-Path $target) -and (Get-Item $target).LastWriteTimeUtc -gt $newestSource) {
    Write-Host 'sensor sidecar is up to date'
    exit 0
}

$publishDir = Join-Path $project 'bin\publish'
Write-Host 'publishing sensor sidecar...'
dotnet publish $project -c Release -o $publishDir --nologo -v quiet
if ($LASTEXITCODE -ne 0) { throw "dotnet publish failed ($LASTEXITCODE)" }

New-Item -ItemType Directory -Force $binDir | Out-Null
Copy-Item (Join-Path $publishDir 'frameculprit-sensors.exe') $target -Force
Write-Host "sensor sidecar -> $target"
