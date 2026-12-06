<p align="center"><img src="docs/icon.png" width="128" height="128" alt="L10nKit app icon" /></p>

<h1 align="center">L10nKit</h1>

<p align="center">
  <b>A free, local-first localization manager for mobile teams.</b><br />
  <sub>An offline alternative to POEditor and Lokalise for iOS, Android, Kotlin Multiplatform and Flutter. By l2techlabs</sub>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue.svg" alt="License: MIT" /></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey.svg" alt="Platforms: macOS, Windows, Linux" />
  <a href="https://github.com/l2techlabs/l10n-kit/actions/workflows/ci.yml"><img src="https://github.com/l2techlabs/l10n-kit/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/l2techlabs/l10n-kit"><img src="https://api.scorecard.dev/projects/github.com/l2techlabs/l10n-kit/badge" alt="OpenSSF Scorecard" /></a>
  <a href="https://www.bestpractices.dev/projects/17553"><img src="https://www.bestpractices.dev/projects/17553/badge" alt="OpenSSF Best Practices" /></a>
  <a href="#is-l10nkit-safe"><img src="https://slsa.dev/images/gh-badge-level2.svg" alt="SLSA Build Level 2" height="20" /></a>
</p>

<p align="center">
  <a href="https://github.com/l2techlabs/l10n-kit/releases/latest/download/L10nKit-arm64.dmg"><b>⬇ macOS (Apple Silicon)</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/l2techlabs/l10n-kit/releases/latest/download/L10nKit-x64.dmg"><b>⬇ macOS (Intel)</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/l2techlabs/l10n-kit/releases/latest/download/L10nKit-Setup.exe"><b>⬇ Windows</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/l2techlabs/l10n-kit/releases/latest/download/L10nKit-x86_64.AppImage"><b>⬇ Linux</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/l2techlabs/l10n-kit/releases">All releases</a>
</p>

> **Status:** v0.1 in development. Not released yet.

- **No server, no account.** Your strings live on your machine and in a folder you choose.
- **Mobile formats first:** iOS String Catalogs (`.xcstrings`), Android `strings.xml`, Compose Multiplatform resources, Flutter `.arb`, JSON (nested or flat) and web apps using i18next (`locales/<lang>/<namespace>.json`). Round trips are byte-exact.
- **Spreadsheets for translators.** Export every string to Excel (`.xlsx`) or CSV, one row per key and one column per language, and import the file they send back. See [Working with translators](#working-with-translators).
- **You choose what to export.** Tick the platforms you need; nothing is written until you do.
- **Bring your own AI key.** Translate missing strings with OpenAI, OpenRouter or a local Ollama model. Keys stay in your OS keychain. AI output lands as *AI draft* for review, with placeholder and plural checks.
- **Team sync through your own folder** (Google Drive, OneDrive, Dropbox or Git), with conflict badges instead of lost edits. **Experimental in v0.1.**
- **Fast at scale:** 50,000 keys × 30 locales, filter and search in under 150 ms.

---

## How it works

A project is a folder named `<Name>.l10nkit`. Put it anywhere, including a synced cloud folder:

```
MyApp.l10nkit/
  project.json                       written once
  changes/<device-id>/<stamp>.jsonl  each device writes only its own files, never edits them
```

Each installation appends its edits as new files, so a cloud client never sees two writers on one file and never makes "conflicted copies". Every app builds a local SQLite index from those files (in its app-data folder, never in the shared folder). When two people edit the same string, the later edit shows and the cell gets a **conflict** badge; the other version is one click away.

Your platform files (`Localizable.xcstrings`, `res/values*/strings.xml`, …) are imports and exports. L10nKit never edits them in place: you import, edit and translate, then export the platforms you pick.

### Supported formats

| Platform | Files | Notes |
| --- | --- | --- |
| iOS | `<Table>.xcstrings` | All languages in one file, as Xcode writes it |
| Android | `res/values[-<lang>]/<name>.xml` | `<string>` and `<plurals>`; string arrays are kept as raw values |
| Kotlin Multiplatform | `composeResources/values[-<lang>]/<name>.xml` | Compose Multiplatform resources |
| Flutter | `<name>_<lang>.arb` | ICU placeholders and plurals |
| JSON | `<lang>.json` or `<lang>/<namespace>.json` | ICU strings; nested or flat |
| Web (i18next) | `<lang>.json` or `locales/<lang>/<namespace>.json` | `{{name}}` placeholders; plurals as `key_one`, `key_other`, … (selected by `count`). Formatted values such as `{{price, currency}}` are kept as they are |
| Spreadsheet | `strings.xlsx` or `strings.csv` | For translators, not for your app. Also reads `.xls` and `.ods` |

### Working with translators

1. **Export > Spreadsheet (CSV/Excel)**, choose a folder and a file type (Excel is the default). L10nKit writes `strings.xlsx` or `strings.csv`.
2. Send the file. It has one row per key and these columns: `namespace`, `key`, `plural`, `description`, then one column per language code (the source language first). A plural has one row per form (`one`, `few`, `other`, …), including every form each language needs, so Arabic shows six rows.
3. Translators fill in the empty cells. Placeholders look like `{name}` and must stay as they are. An empty cell means "no translation": importing never deletes or clears anything.
4. **Import > Spreadsheet (CSV/Excel)** and pick the file they return. The preview lists what changes before anything is applied.

Every key goes into the sheet under its own name, whatever platforms it is limited to. Keys marked "do not translate" show only their source text, and translations typed for them are ignored on import. CSV files are UTF-8 (with a byte order mark so Excel opens them correctly); comma, semicolon and tab separators are all read. Cells that a spreadsheet would run as a formula (starting with `=`, `+`, `-` or `@`) get a leading `'` in CSV files, which import removes again.

## Is L10nKit safe?

L10nKit isn't code-signed by Apple or Microsoft (that needs paid developer accounts), so your system warns on first launch. Instead, every release comes with evidence you can check yourself:

| Check | What it tells you | How to see it |
| --- | --- | --- |
| **Open source** | Every line of code is public and reviewable. | This repository |
| **Built by GitHub Actions, not on a laptop** | Installers are built from the tagged commit by the public [Release workflow](.github/workflows/release.yml), and publishing needs a maintainer's approval. | [Actions tab](https://github.com/l2techlabs/l10n-kit/actions/workflows/release.yml) |
| **Signed build provenance** ([SLSA](https://slsa.dev) Build Level 2) | Cryptographic proof that a file came from that workflow and that exact commit, and wasn't changed since. | `gh attestation verify L10nKit-arm64.dmg --repo l2techlabs/l10n-kit` |
| **Checksums** | `SHA256SUMS.txt` lists every file in the release. | `shasum -a 256 -c SHA256SUMS.txt --ignore-missing` |
| **Signed updates** | The in-app updater installs only files signed with the L10nKit release key, and each signature is bound to its version. | `latest.json` and the `.sig` files in each release |
| **VirusTotal scan** | Each installer is scanned by about 70 antivirus engines. | Links in each [release's notes](https://github.com/l2techlabs/l10n-kit/releases/latest) |
| **OpenSSF Scorecard** | An independent rating of the project's security practices. | [Scorecard report](https://scorecard.dev/viewer/?uri=github.com/l2techlabs/l10n-kit) |
| **OpenSSF Best Practices** (passing) | The project meets the Open Source Security Foundation's best-practices checklist: automated tests, static and dynamic analysis, private vulnerability reporting and secure delivery. | [Badge details](https://www.bestpractices.dev/projects/17553) |
| **Automated code scanning** | CodeQL (TypeScript, Rust and workflows), secret scanning and Dependabot watch every change. | [Security tab](https://github.com/l2techlabs/l10n-kit/security) |
| **No tracking** | No analytics, no accounts. The app connects only to the AI provider you configure and to GitHub Releases to check for updates. | Settings → About |

Unsigned apps occasionally get a false alarm from one or two lesser-known antivirus engines. If that happens, the signed provenance above is the stronger proof that the file is exactly what this repository built. To report a real security problem, see [SECURITY.md](SECURITY.md).

## Install

Download the installer for your system from the links above.

### Opening an unsigned build

Builds aren't code-signed by Apple or Microsoft, so each system warns once on first launch.

#### macOS

Release builds are ad-hoc signed but not notarized by Apple. On first launch macOS shows **"L10nKit" Not Opened: Apple could not verify "L10nKit" is free of malware…**. This is expected. Click **Done** (not *Move to Bin*), then:

**macOS 15 Sequoia and later**

1. Open **System Settings → Privacy & Security**.
2. Scroll down to **Security**. Next to *"L10nKit" was blocked to protect your Mac*, click **Open Anyway**.
3. Confirm with your password or Touch ID, then click **Open**.

**macOS 14 Sonoma and earlier:** in Finder, **right-click** (or Control-click) `L10nKit.app` in Applications, choose **Open**, then click **Open** again.

You only need to do this once per install. If you prefer Terminal, removing the download quarantine flag does the same thing:

```bash
xattr -dr com.apple.quarantine /Applications/L10nKit.app
```

**API keys and updates on macOS:** because each build is ad-hoc signed, macOS may ask again for access to the stored API key after an update. Click **Always Allow**. (This behaviour is being tested before the first release; see [docs/RELEASING.md](docs/RELEASING.md).)

#### Windows

Microsoft Defender SmartScreen may show **"Windows protected your PC"**. Click **More info → Run anyway**.

#### Linux

Make the AppImage executable (`chmod +x L10nKit-x86_64.AppImage`) and run it. If it doesn't start, install `libfuse2` (Ubuntu 22.04+: `sudo apt install libfuse2t64` or `libfuse2`), or use the `.deb` instead. Linux is supported on a best-effort basis.

## Build from source

Prerequisites: [Rust](https://rustup.rs) (stable), Node.js 22.12+ and npm, and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

```bash
npm install
npm run dev          # run the app
npm test             # frontend tests (Vitest)
cargo test           # Rust tests (core, formats, ai, app)
npm run lint         # ESLint
npm run build        # typecheck and build the frontend
```

Performance probe on a generated 50,000 × 30 project:

```bash
cargo run --release -p l10nkit-core --example fixture -- gen /tmp/fx 50000 30
cargo run --release -p l10nkit-core --example fixture -- bench /tmp/fx/Fixture-50000x30.l10nkit /tmp/fx/data
```

## Project structure

```
apps/desktop/src         React UI (renders, never owns data); src/bindings.ts is generated from Rust
apps/desktop/src-tauri   Tauri shell: typed commands, keychain, folder watcher, import/export bridge, updater
crates/core              model, change log, merge rules, SQLite index, undo (no Tauri, no network)
crates/formats           xcstrings, Android/Compose XML, ARB, JSON; placeholder and plural conversion
crates/ai                provider trait, OpenAI-compatible adapter, prompt building, output checks
fixtures/                sample files per platform (the iOS one is written by Xcode)
PLAN.md                  the v0.1 spec and decision log
```

## Contributing

Bug reports, sample files and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

[MIT](LICENSE)
