# Security policy

## Reporting a vulnerability

Please **don't open a public issue** for security problems. Report them privately through GitHub instead:

**[Report a vulnerability](https://github.com/l2techlabs/l10n-kit/security/advisories/new)**

Include what you found, how to reproduce it, and which version and operating system you used. You'll get a reply within a few days, and a fix is released as soon as possible. We're happy to credit you in the release notes.

## Supported versions

Only the [latest release](https://github.com/l2techlabs/l10n-kit/releases/latest) gets security fixes. L10nKit updates itself, so staying current is one click.

## What L10nKit protects

- **API keys** live only in the OS keychain (macOS Keychain, Windows Credential Manager, Secret Service on Linux). They are never written to project files, settings, logs, or sent to the user interface.
- **Network:** the app talks only to the AI provider you configure (directly over HTTPS, no proxy) and to GitHub Releases for update checks. No telemetry.
- **The user interface has no file-system, shell or HTTP access.** Every file and network operation goes through typed commands in the Rust core, and the window runs under a strict Content Security Policy with no remote origins.
- **Shared project folders are untrusted input.** Change files from other machines are size-limited and validated (ids, locale codes, line length), never used as file paths, and rendered as text. Export destinations are local settings that a shared project cannot change.
- **Authorship is not authenticated.** Anyone who can write to a shared project folder can write any change. The folder's sharing settings are the access control.

## How releases are protected

- Installers are built only by the [Release workflow](.github/workflows/release.yml), and publishing needs a maintainer's approval.
- Only admins can create or move `v*` release tags, and `main` can't be force-pushed or deleted.
- Every installer has a signed [build attestation](https://docs.github.com/actions/security-guides/using-artifact-attestations). Check one with:
  ```bash
  gh attestation verify L10nKit-arm64.dmg --repo l2techlabs/l10n-kit
  ```
  The same provenance is attached to each release as `L10nKit-vX.Y.Z.intoto.jsonl`.
- Update artifacts are signed with the L10nKit updater key, stored as the `TAURI_SIGNING_PRIVATE_KEY` secret of the `release` environment and used only after approval. The in-app updater refuses any update whose signature doesn't match the public key built into the app, or whose signed version differs from the announced one.
- Every installer is uploaded to [VirusTotal](https://www.virustotal.com) when it's released; scan links are at the end of each release's notes.
- The project holds the [OpenSSF Best Practices badge](https://www.bestpractices.dev/projects/17553) (passing).
- The [OpenSSF Scorecard](https://scorecard.dev/viewer/?uri=github.com/l2techlabs/l10n-kit) rates the project's security practices weekly, and CodeQL, secret scanning (with push protection) and Dependabot run on every change.
- Builds aren't code-signed by Apple or Microsoft, so the first launch shows a system warning (see the README).
