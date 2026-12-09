# Downloads the pinned Intel PresentMon console build and places it where Tauri's `externalBin` expects it.
# The download is checked against a pinned SHA-256 and Intel's Authenticode signature; a mismatch fails the build.
# PresentMon is MIT-licensed: https://github.com/GameTechDev/PresentMon

$ErrorActionPreference = 'Stop'

$version = '2.6.0'
$url = "https://github.com/GameTechDev/PresentMon/releases/download/v$version/PresentMon-$version-x64.exe"
$sha256 = 'B2A706BC6AD475749E3B7E3409263AA1E6906D45BDCF993F6DBC0F660188F1AF'

$root = Split-Path -Parent $PSScriptRoot
$binDir = Join-Path $root 'src-tauri\binaries'
$target = Join-Path $binDir 'presentmon-x86_64-pc-windows-msvc.exe'

if ((Test-Path $target) -and (Get-FileHash $target -Algorithm SHA256).Hash -eq $sha256) {
    Write-Host "PresentMon $version is up to date"
    exit 0
}

New-Item -ItemType Directory -Force $binDir | Out-Null
$tmp = Join-Path ([IO.Path]::GetTempPath()) "presentmon-$version-$([guid]::NewGuid()).exe"
Write-Host "downloading PresentMon $version..."
Invoke-WebRequest -UseBasicParsing $url -OutFile $tmp

try {
    $hash = (Get-FileHash $tmp -Algorithm SHA256).Hash
    if ($hash -ne $sha256) { throw "PresentMon hash mismatch: got $hash, expected $sha256" }
    $sig = Get-AuthenticodeSignature $tmp
    if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'O=Intel Corporation') {
        throw "PresentMon signature check failed: $($sig.Status) $($sig.SignerCertificate.Subject)"
    }
    Move-Item $tmp $target -Force
    Write-Host "PresentMon $version -> $target"
}
finally {
    if (Test-Path $tmp) { Remove-Item $tmp -Force }
}
