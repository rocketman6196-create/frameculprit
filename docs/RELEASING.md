# Releasing FrameCulprit

The source is public in **`rocketman6196-create/frameculprit`** (MIT) since 2026-12-09, and its Releases hold the
installers, `latest.json` and release notes. Day-to-day work happens in the private repository
`rocketman6196-create/Framesense`, which keeps the full history; each version's source goes to the public `main` as
one commit with `scripts\publish-source.ps1` (see "Publish the source" below). Installed copies of FrameCulprit read
`releases/latest/download/latest.json` from the public repository once a day.

## One-time setup

1. **Back up the updater key.** `%USERPROFILE%\.tauri\hitchwise-updater.key` and
   `hitchwise-updater.password.txt` sign every update. Copy both to a password manager or an offline drive. If
   they're lost, installed copies can never update again (users would have to reinstall by hand). Never commit them.
   (The files keep the name the app had until 1.1.0. It's the same key, which is why copies installed as Hitchwise
   accept FrameCulprit as an update.)
2. **The public repository** `rocketman6196-create/frameculprit` already exists (it was `Framesense-releases`, then `hitchwise`,
   until 2026-12-08; GitHub redirects both, and copies installed as Hitchwise find their updates through that
   redirect, so never create a repository with either old name). Its `main` branch holds the source, including the
   `README.md` and `.github/ISSUE_TEMPLATE/` it shows. The website is not there; it's on Cloudflare Pages (see the
   end of this file).
3. **Create a fine-grained token** (GitHub → Settings → Developer settings → Fine-grained tokens): repository
   access *Only select repositories* → `frameculprit`; permission *Contents: Read and write*. Expiry: the
   longest you're comfortable with; put a reminder in your calendar to renew it.
4. **Add three secrets** to this repository (Settings → Secrets and variables → Actions), or with the GitHub CLI:

   ```powershell
   gh secret set TAURI_SIGNING_PRIVATE_KEY < "$env:USERPROFILE\.tauri\hitchwise-updater.key"
   gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD < "$env:USERPROFILE\.tauri\hitchwise-updater.password.txt"
   gh secret set RELEASES_TOKEN   # paste the token when asked
   ```

## Each release

1. Set the new version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`, then run
   `pnpm check-version`.
2. Add a `## <version> - <date>` section at the top of `CHANGELOG.md`. Release notes are made from it, and the
   release fails without one.
3. Commit, then tag and push:

   ```powershell
   git tag v1.0.1
   git push origin master v1.0.1
   ```

4. Watch the **Release** workflow (about 20–30 minutes). It checks the tag matches the version, runs the tests,
   builds and signs the installer, and publishes the release with `FrameCulprit_<version>_x64-setup.exe`, its
   `.sig`, `latest.json` and `FrameCulprit-setup.exe` (the stable name the website links to). The notes include the
   SHA-256.
5. **Check it**: download `FrameCulprit-setup.exe` from the release page and install it on a PC with the previous
   version; within a minute of starting, FrameCulprit should show **Restart to update** (or use Settings → About →
   Check now).
6. **Antivirus**: upload the installer to [VirusTotal](https://www.virustotal.com). If Microsoft Defender flags it
   (closing apps, ETW and an optional kernel driver can look suspicious to heuristics), submit it as a false
   positive at [Microsoft's submission portal](https://www.microsoft.com/wdsi/filesubmission) as a software
   developer. Unsigned installers also build SmartScreen reputation slowly; that's expected until code signing.

**Pre-releases**: a version with a suffix (`1.1.0-beta.1`) is published as a GitHub pre-release. The updater never
offers it, because GitHub's `latest` skips pre-releases; testers install it by hand.

**A broken release**: publish a fixed version with a higher number. Deleting a release doesn't help users who
already updated, and installed copies only move forward.

**Rust version**: the workflows use a fixed one. Before pushing, run Clippy with the same version, since a newer one is
stricter: `cargo +1.101.0 clippy --workspace --all-targets -- -D warnings` in `src-tauri`.

## Release from this PC

Until `RELEASES_TOKEN` is set, CI can't publish, so a release is built and published here. It is the same build
and the same script CI runs. Don't push the `v*` tag while the secret is missing: the workflow would start and fail.

```powershell
$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content "$env:USERPROFILE\.tauri\hitchwise-updater.key" -Raw
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = Get-Content "$env:USERPROFILE\.tauri\hitchwise-updater.password.txt" -Raw
pnpm tauri build --config src-tauri/tauri.release.conf.json
scripts\make-release.ps1 -DryRun   # writes src-tauri\target\release-upload\; read notes.md and latest.json
scripts\make-release.ps1           # publishes with your gh sign-in
```

## Publish the source

After a release (or any change worth sharing), copy the committed tree to the public `main` as one commit:

```powershell
scripts\publish-source.ps1          # builds the commit in a temp folder and shows what changed
scripts\publish-source.ps1 -Push    # the same, then pushes it
```

It publishes only committed, tracked files, authored with the GitHub no-reply address, so the private history and
your e-mail address stay private. It never force-pushes. It doesn't touch Releases, so the updater is unaffected.

## The website

`website/` is published to Cloudflare Pages (`https://frameculprit.pages.dev/`) by `scripts\publish-website.ps1`,
which uploads the folder with Wrangler. Run it after changing the site; a release doesn't need it, because the
download buttons read the newest release from GitHub. See [website/README.md](../website/README.md).

## Costs

Private repositories get 2,000 free GitHub Actions minutes a month, and Windows runners count double, so about
1,000 Windows minutes. CI takes roughly 15 minutes per push (less once its caches are warm) and a release roughly
25, which leaves room for a few dozen pushes and several releases a month. In the public repository, Actions
minutes and downloads are free and unmetered.
