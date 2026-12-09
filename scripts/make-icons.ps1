# Draws every FrameCulprit icon from one file, src-tauri/icons/app-icon.svg: the app, installer and
# taskbar icons in src-tauri/icons, and the Xbox Game Bar widget's tiles in gamebar-widget.
# app-icon.svg is the FrameCulprit mark from src/ui/icons.tsx (MARK_PATH) on the app's background,
# the same drawing as website/icon.svg. Run this after changing it; the results are committed.
#
#   scripts\make-icons.ps1

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$icons = Join-Path $root 'src-tauri\icons'
$svg = Join-Path $icons 'app-icon.svg'
$widget = Join-Path $root 'gamebar-widget'
# The app's background (--bg in src/styles/tokens.css), behind the widget's wide tile and splash screen.
$background = '#0b0c0e'

if (-not (Test-Path $svg)) { throw "Missing $svg." }

$tmp = Join-Path ([IO.Path]::GetTempPath()) ('frameculprit-icons-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
Push-Location $root
try {
    # The app's own set: icon.ico, icon.icns, icon.png and the sized PNGs tauri.conf.json lists.
    pnpm tauri icon $svg
    if ($LASTEXITCODE -ne 0) { throw 'tauri icon failed.' }
    # FrameCulprit is Windows only; the phone icons aren't kept.
    foreach ($extra in 'android', 'ios') {
        $dir = Join-Path $icons $extra
        if (Test-Path $dir) { Remove-Item $dir -Recurse -Force }
    }

    # The sizes the widget's tiles are put together from.
    # Quoted, or PowerShell hands the list over as separate words.
    pnpm tauri icon $svg --png '44,50,60,90,120,180,248,256' --output $tmp
    if ($LASTEXITCODE -ne 0) { throw 'tauri icon failed.' }
}
finally {
    Pop-Location
}

Add-Type -AssemblyName System.Drawing

# Writes one widget image: the icon at $Icon pixels, centred on a $Width x $Height canvas that is
# see-through unless $Fill is set.
function Save-Tile {
    param([string]$Path, [int]$Width, [int]$Height, [int]$Icon, [string]$Fill)
    $source = Join-Path $tmp "${Icon}x${Icon}.png"
    if (-not (Test-Path $source)) { throw "tauri icon didn't write $source." }
    $image = [System.Drawing.Image]::FromFile($source)
    $canvas = New-Object System.Drawing.Bitmap $Width, $Height, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($canvas)
    try {
        if ($Fill) { $g.Clear([System.Drawing.ColorTranslator]::FromHtml($Fill)) }
        else { $g.Clear([System.Drawing.Color]::Transparent) }
        $x = [int][math]::Floor(($Width - $Icon) / 2)
        $y = [int][math]::Floor(($Height - $Icon) / 2)
        # Same size in and out, so the pixels are copied, not resampled.
        $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::NearestNeighbor
        $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::Half
        $g.DrawImage($image, (New-Object System.Drawing.Rectangle $x, $y, $Icon, $Icon))
        $canvas.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
    }
    finally {
        $g.Dispose(); $canvas.Dispose(); $image.Dispose()
    }
}

try {
    $assets = Join-Path $widget 'Assets'
    # Edge to edge: Windows puts these on its own plate.
    Save-Tile (Join-Path $assets 'Square44x44Logo.png') 44 44 44
    Save-Tile (Join-Path $assets 'Square44x44Logo.targetsize-256.png') 256 256 256
    Save-Tile (Join-Path $assets 'StoreLogo.png') 50 50 50
    Save-Tile (Join-Path $widget 'GameBar\icon.png') 256 256 256
    # Start tiles, with room around the icon.
    Save-Tile (Join-Path $assets 'SmallTile.png') 71 71 60
    Save-Tile (Join-Path $assets 'Square150x150Logo.png') 150 150 120
    Save-Tile (Join-Path $assets 'LargeTile.png') 310 310 248
    # Wide tile and splash screen, on the app's background.
    Save-Tile (Join-Path $assets 'Wide310x150Logo.png') 310 150 90 $background
    Save-Tile (Join-Path $assets 'SplashScreen.png') 620 300 180 $background
}
finally {
    if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force }
}

Write-Host 'src-tauri/icons and gamebar-widget: every icon redrawn from app-icon.svg'
