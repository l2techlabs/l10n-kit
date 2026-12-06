# Contributing to L10nKit

Thanks for helping! L10nKit is a local-first localization manager for mobile teams, built with Tauri v2 (Rust) and React, TypeScript and Vite. It runs on macOS, Windows and Linux.

## Getting started

```bash
git clone https://github.com/l2techlabs/l10n-kit.git
cd l10n-kit
npm install
npm run dev
```

You need Node.js 22.12+, stable Rust ([rustup](https://rustup.rs)) and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

## Before you open a pull request

```bash
npm run lint -- --max-warnings 0             # ESLint, no warnings allowed
npm test                                     # Vitest UI tests
npm run build                                # typecheck + production build
cargo fmt --all --check                      # Rust formatting
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                       # Rust unit, property and fuzz tests
```

CI runs all of them on macOS, Windows and Linux for every pull request. If you change a Tauri command, regenerate the TypeScript bindings with `cargo test -p l10nkit export_bindings`; CI fails when they are stale.

## Where things live

| Folder | What's there |
| --- | --- |
| `crates/core/` | The project store: change log, merge rules, SQLite index, queries |
| `crates/formats/` | Import and export for `.xcstrings`, Android XML, Compose Multiplatform, ARB and JSON |
| `crates/ai/` | Bring-your-own-key AI translation (OpenAI-compatible APIs, Ollama) |
| `apps/desktop/src-tauri/` | The Tauri shell: commands, sync, settings, keychain |
| `apps/desktop/src/` | The React UI |
| `fixtures/` | Sample files per platform, used by the format tests |
| `docs/` | Release and maintainer docs |

`PLAN.md` is the design spec; its decision log records why things are the way they are.

## Guidelines

- **Changes come with tests.** Bug fixes and features need a test next to the code they change. Code that parses untrusted files (imports, change files from other devices) also gets a property-based test (`proptest`), like `crates/formats/tests/fuzz.rs` and `crates/core/tests/convergence.rs`.
- **Imports and exports must round-trip.** A file imported and exported unchanged must come out byte-identical; the fixture tests check this.
- **Secrets stay in the OS keychain.** API keys never go into project files, settings, logs or the webview.
- **No `unsafe` Rust, no shell commands built from input.**
- **Windows and Linux help is especially welcome.** The maintainers test on macOS, so reports and fixes from other platforms make a big difference.

## Reporting bugs and ideas

Use the [issue templates](https://github.com/l2techlabs/l10n-kit/issues/new/choose). For security problems, see [SECURITY.md](SECURITY.md) instead.

By contributing you agree that your work is released under the [MIT License](LICENSE), and to follow the [Code of Conduct](CODE_OF_CONDUCT.md).
