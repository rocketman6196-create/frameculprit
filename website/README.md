# FrameCulprit website

Plain HTML, CSS and JavaScript with no build step. Cloudflare Pages serves it at
**https://frameculprit.pages.dev/** (project `frameculprit`, uploaded directly; no git repository is connected). No
cookies, analytics or third-party requests except GitHub's public API (latest version and release notes).

| File | What it is |
|---|---|
| `index.html` | Home: hero (text beside the app window, measured footprint, frame-time trace), how it works, feature tiles, recording, safety, comparison, install steps, FAQ |
| `changelog.html` | Release notes, read live from GitHub Releases |
| `privacy.html` | What the app and the site do with data |
| `404.html` | Not found |
| `robots.txt`, `sitemap.xml` | For search engines; add a new page's short address to the sitemap |
| `_headers` | Cloudflare Pages response headers: the Content Security Policy and caching for fonts and images |
| `_redirects` | Cloudflare Pages redirects: `/download` and `/releases` |
| `assets/site.css`, `assets/site.js` | Styles, and the script: download buttons, the hero's frame-time trace, the changelog |
| `assets/tokens.css`, `assets/fonts/` | Copied from the app by `scripts/sync-website.ps1` |
| `assets/img/` | Screenshots of the app with mock data, and `og.png`, the image shown when the link is shared |
| `icon.svg` | The FrameCulprit mark (`MARK_PATH` in `src/ui/icons.tsx`) |

## Rules the pages follow

- **Relative paths.** The pages work from any folder, so they can be previewed anywhere. The exception is
  `404.html`: Cloudflare serves it for a missing page at any depth, so its paths start with `/`.
- **No inline styles or scripts.** A Content Security Policy only allows the site's own files and `api.github.com`.
  It is set twice: in `_headers` for the live site, and in a `<meta>` tag on each page so a local preview follows
  it too. Keep the two the same. Put styles in `site.css` and behaviour in `site.js`.
- **Addresses without `.html`.** Cloudflare serves `changelog.html` at `/changelog` and redirects the long form,
  so the canonical links use the short one. Links between pages keep `.html`, which also works locally.
- **Download buttons** link to `releases/latest/download/FrameCulprit-setup.exe`. `site.js` adds the version and size,
  and the SHA-256 in the install section. With no release published they say "First release coming soon".
- **Nothing made up.** No invented reviews, download counts or test results. The footprint numbers are the measured
  ones in the main README.

## Preview locally

```powershell
python -m http.server 4173 --directory website
# then open http://localhost:4173/
```

`_headers` and `_redirects` only take effect on Cloudflare.

## Publish

```powershell
scripts\publish-website.ps1 -DryRun   # list the files
scripts\publish-website.ps1           # upload to Cloudflare Pages; live within seconds
```

It runs Wrangler on demand, so nothing is installed in the project. One-time setup, already done on the
development PC: sign in with `wrangler login`, and create the project with
`wrangler pages project create frameculprit --production-branch main --force` (the exact commands are at the top of
the script). `--force` makes a classic Pages project; without it Wrangler tries to make a Worker instead.

## New screenshots

Start the UI with mock data (`pnpm dev`) and capture `http://localhost:1420/?admin` at 1440 px wide and twice the
pixel density with a headless browser. Pages are switched with Ctrl+1 to Ctrl+6, and each card is captured by its
element (`.verdict-card`, `.graph-card`, `.apps-card`, `.net-card`, `.frames`), then saved as WebP. Wait for the
bottleneck check to finish "Analysing" first. `frametime.webp` (`.graph-card`) and `check.webp` (the first two
`.setup-group`s of PC check, Ctrl+5) are taken at 1256 px wide, so they come out 1000 px across; make the window
tall enough (about 3200 px) that the graph is inside it, or it comes out blank. The mock data is random: retake the
frame-time graph until its labels name causes and don't overlap. The hero is `?shot` at 1440 × 1284 and 2400/1440
density.

`timeline.webp` is the `.timeline` of the third session's report with 14 px around it (`?nogame&admin`, History, 1440 px
wide), with the pointer on a stutter that names an app. `culprits.webp` is the first `.section` of History → Games at
1040 px wide. Both are at twice the pixel density.

The recording pictures: `rec-strip.webp` is the `.rec-strip` element of `http://localhost:1420/?admin&rec`, and
`rec-rate.webp` the "Frame rate" section of the Recording page (Ctrl+6), both at twice the pixel density. The
strip is at 1440 px wide; the frame rate at 856 px, where the menu folds to icons and the section is 760 px across,
so its text stays readable on the site.

Feature tiles show each card no larger than it appears in the app (`w-417` to `w-944` in `site.css` hold the
widths); a new picture needs its own width class if it should keep that rule.

After changing `src/styles/tokens.css` or the fonts, run `scripts\sync-website.ps1`.
