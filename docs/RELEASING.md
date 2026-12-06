# Releasing L10nKit

## One-time GitHub setup (owner)

Done on 2026-12-06 (see the PLAN.md decision log). The updater key pair is in the git-ignored `.secrets/` folder (`l10nkit-updater.key`, `.key.pub`, `.password`); keep a backup elsewhere, because losing it means installed apps can't update. To redo the setup:

1. **Updater key.** On your own machine (never in CI, never committed):
   ```bash
   npm run tauri -- signer generate -w .secrets/l10nkit-updater.key
   ```
   - Paste the printed **public** key into `apps/desktop/src-tauri/tauri.conf.json` → `plugins.updater.pubkey` and commit it.
   - Store the **private** key file contents as the secret `TAURI_SIGNING_PRIVATE_KEY`, and its password as `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, both on the `release` environment only.
2. **Environment:** Settings → Environments → `release` with yourself as required reviewer.
3. **Secrets:** `VT_API_KEY` (free VirusTotal key) on the `release` environment. Optional: without it the scan step is skipped.
4. **Rules:** a tag ruleset for `v*` (only admins create or move), branch protection on `main` (no force push, no deletion, required CI).
5. **Security settings:** private vulnerability reporting; secret scanning with push protection; Dependabot alerts; register on [bestpractices.dev](https://www.bestpractices.dev) and add the badge to the README.

## Cutting a release

1. While you work, add notes under `## [Unreleased]` in `CHANGELOG.md` (`### Added`, `### Fixed`, …).
2. On an up-to-date, clean `main`, run:
   ```bash
   npm run release:prepare            # patch: 0.1.0 → 0.1.1
   npm run release:prepare -- minor   # 0.1.0 → 0.2.0
   npm run release:prepare -- major   # 0.1.0 → 1.0.0
   ```
   It finds the last released version from the git tags (a version without a tag yet, like the first `0.1.0`, is released as is), writes the new version to `package.json`, `apps/desktop/package.json`, `package-lock.json`, `Cargo.toml` and both `Cargo.lock` files, moves the `Unreleased` notes under `## [x.y.z] - <date>`, commits `Release vX.Y.Z` and creates the tag. It stops if `Unreleased` is empty. Add `--dry-run` to only see what it would do.
3. Push both: `git push origin main vX.Y.Z`.
4. The Release workflow builds macOS (arm64, x64), Windows and Linux, then waits for your approval: open the run (Actions → Release) → **Review deployments** → tick `release` → **Approve and deploy**.
5. After approval it signs the update artifacts (`*.app.tar.gz`, `L10nKit-Setup.exe`, `L10nKit-x86_64.AppImage`) with `--app-version`, writes `latest.json` and `SHA256SUMS.txt`, attests provenance, publishes the release with the CHANGELOG notes and appends VirusTotal links. The site's download buttons and version badge pick up the new release automatically.

If a build fails before approval, nothing is published: fix it on `main`, re-create the tag on the fixed commit and push it again with `--force-with-lease` (admins may move release tags). If publishing fails after approval, re-run the failed job.

## Tests before the first public release (owner, manual)

Record results in PLAN.md section 15.

1. **Updater on an ad-hoc-signed macOS build.** Install v0.1.0, publish v0.1.1, use Settings → About → Check for updates. Expected: installs and relaunches without a Gatekeeper prompt. Also confirms that signatures made in the publish job (after the build) are accepted.
2. **Keychain after an update (macOS).** Save an API key in v0.1.0, update to v0.1.1, run a translation. Record whether macOS asks for keychain access again. If it asks on every update, document it in the README (already noted) and investigate a free stable identity such as a self-signed certificate.
3. **Windows SmartScreen.** Fresh Windows machine: the README steps match what appears. Update from one version to the next works (passive NSIS install).
4. **Fresh installs.** A fresh macOS and a fresh Windows machine can install by following the README.
