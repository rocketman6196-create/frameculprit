# Copies the app's design tokens and fonts into website/assets, so the site looks like the app.
# The website has no build step (Cloudflare Pages serves website/ as it is), so the copies are committed.
# Run after changing src/styles/tokens.css or the fonts. website/icon.svg is the FrameCulprit mark from
# src/ui/icons.tsx (MARK_PATH) on the app's background, the same drawing as src-tauri/icons/app-icon.svg.
# If the mark changes, change both by hand and run scripts/make-icons.ps1 for the app's and widget's icons.

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$assets = Join-Path $root 'website\assets'
$fonts = Join-Path $assets 'fonts'
New-Item -ItemType Directory -Force $fonts | Out-Null

Copy-Item (Join-Path $root 'src\styles\tokens.css') (Join-Path $assets 'tokens.css') -Force

# The same weights the app bundles (src/styles/fonts.ts), Latin only.
$wanted = @(
    @{ pkg = 'space-grotesk'; weights = 500, 600, 700 },
    @{ pkg = 'inter'; weights = 400, 500, 600 },
    @{ pkg = 'jetbrains-mono'; weights = 400, 500 }
)
$keep = @('LICENSE.txt')
foreach ($f in $wanted) {
    foreach ($w in $f.weights) {
        $name = "$($f.pkg)-latin-$w-normal.woff2"
        $src = Join-Path $root "node_modules\@fontsource\$($f.pkg)\files\$name"
        if (-not (Test-Path $src)) { throw "Missing $src. Run pnpm install first." }
        Copy-Item $src (Join-Path $fonts $name) -Force
        $keep += $name
    }
}
# Fonts the app no longer uses don't stay on the site.
Get-ChildItem $fonts -File | Where-Object { $keep -notcontains $_.Name } | Remove-Item -Force

# The fonts are under the SIL Open Font License, which asks for the licence to travel with them.
$licence = foreach ($f in $wanted) {
    "==== $($f.pkg) ====`n"
    Get-Content (Join-Path $root "node_modules\@fontsource\$($f.pkg)\LICENSE") -Raw
}
Set-Content (Join-Path $fonts 'LICENSE.txt') ($licence -join "`n") -Encoding ascii

Write-Host "website/assets: tokens.css, fonts and their licence"
