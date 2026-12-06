# Releasing L10nKit

## One-time GitHub setup (owner)

1. **Updater key.** On your own machine (never in CI, never committed):
   ```bash
   npm run tauri -- signer generate -w ~/.tauri/l10nkit.key
   ```
   - Paste the printed **public** key into `apps/desktop/src-tauri/tauri.conf.json` → `plugins.updater.pubkey` and commit it.
   - Store the **private** key file contents as the secret `TAURI_SIGNING_PRIVATE_KEY`, and its password as `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, both on the `release` environment only.
2. **Environment:** Settings → Environments → `release` with yourself as required reviewer.
3. **Secrets:** `VT_API_KEY` (free VirusTotal key) on the `release` environment. Optional: without it the scan step is skipped.
4. **Rules:** a tag ruleset for `v*` (only admins create or move), branch protection on `main` (no force push, no deletion, required CI).
5. **Security settings:** private vulnerability reporting; secret scanning with push protection; Dependabot alerts; register on [bestpractices.dev](https://www.bestpractices.dev) and add the badge to the README.

## Cutting a release

1. Bump the version in `package.json`, `apps/desktop/package.json` and `Cargo.toml` (`[workspace.package]`); check with `node scripts/check-version.mjs v0.1.0`.
2. Move the `Unreleased` notes in `CHANGELOG.md` under `## [0.1.0] - YYYY-MM-DD`.
3. Commit, tag `v0.1.0`, push the tag.
4. The Release workflow builds macOS (arm64, x64), Windows and Linux, then waits for your approval of the `release` environment.
5. After approval it signs the update artifacts (`*.app.tar.gz`, `L10nKit-Setup.exe`, `L10nKit-x86_64.AppImage`) with `--app-version`, writes `latest.json` and `SHA256SUMS.txt`, attests provenance, publishes the release and appends VirusTotal links.

## Tests before the first public release (owner, manual)

Record results in PLAN.md section 15.

1. **Updater on an ad-hoc-signed macOS build.** Install v0.1.0, publish v0.1.1, use Settings → About → Check for updates. Expected: installs and relaunches without a Gatekeeper prompt. Also confirms that signatures made in the publish job (after the build) are accepted.
2. **Keychain after an update (macOS).** Save an API key in v0.1.0, update to v0.1.1, run a translation. Record whether macOS asks for keychain access again. If it asks on every update, document it in the README (already noted) and investigate a free stable identity such as a self-signed certificate.
3. **Windows SmartScreen.** Fresh Windows machine: the README steps match what appears. Update from one version to the next works (passive NSIS install).
4. **Fresh installs.** A fresh macOS and a fresh Windows machine can install by following the README.
