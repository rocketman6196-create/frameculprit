# Publishes website/ to Cloudflare Pages as a direct upload: no git repository is connected, so the private
# source never leaves this PC and nothing but the site's own files goes up.
#
#   scripts\publish-website.ps1            publish
#   scripts\publish-website.ps1 -DryRun    list what would be published, upload nothing
#
# Needs a Cloudflare sign-in, once per PC:
#   pnpm --allow-build=esbuild --allow-build=workerd dlx wrangler login
# and the Pages project, once ever (--force makes a classic Pages project; without it Wrangler tries a Worker):
#   pnpm --allow-build=esbuild --allow-build=workerd dlx wrangler pages project create frameculprit --production-branch main --force

param(
    [string]$Project = 'frameculprit',
    [string]$Branch = 'main',
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$site = Join-Path $root 'website'
foreach ($f in 'index.html', '404.html', '_headers', 'assets\site.css', 'assets\site.js', 'assets\tokens.css') {
    if (-not (Test-Path (Join-Path $site $f))) { throw "website\$f is missing." }
}

$work = Join-Path ([IO.Path]::GetTempPath()) "frameculprit-pages-$([Guid]::NewGuid().ToString('N').Substring(0, 8))"
$upload = Join-Path $work 'site'
New-Item -ItemType Directory $upload | Out-Null
try {
    # Everything in website/ except its README, which is about the site rather than part of it.
    Get-ChildItem $site -Force | Where-Object { $_.Name -ne 'README.md' } | Copy-Item -Destination $upload -Recurse -Force

    $files = Get-ChildItem $upload -Recurse -File -Force
    $sizeKb = [math]::Round(($files | Measure-Object Length -Sum).Sum / 1KB)
    Write-Host "$($files.Count) files, $sizeKb KB"
    if ($DryRun) {
        $files | ForEach-Object { Write-Host "  $($_.FullName.Substring($upload.Length + 1))" }
        Write-Host 'Dry run: nothing published.'
        return
    }

    $source = (& git -C $root rev-parse --short HEAD).Trim()
    # Wrangler keeps its working files in a .wrangler folder next to the nearest package.json above it. From a bare
    # temporary folder that can be the user's home folder, and a .wrangler folder there makes Wrangler look for
    # its sign-in in it and report "not logged in" from then on. This package.json keeps it in the temporary folder.
    Set-Content (Join-Path $work 'package.json') '{ "private": true }' -Encoding ascii
    # Wrangler runs on demand, so it isn't one of the app's dependencies. Its two build scripts fetch its own binaries.
    Push-Location $work
    try {
        & pnpm --allow-build=esbuild --allow-build=workerd dlx wrangler pages deploy site `
            --project-name $Project --branch $Branch --commit-message "Website from source $source" --commit-dirty=true
        if ($LASTEXITCODE -ne 0) { throw "wrangler pages deploy failed ($LASTEXITCODE). Signed in? See the top of this script." }
    } finally {
        Pop-Location
    }
    Write-Host "Published the $Project project on Cloudflare Pages."
} finally {
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
