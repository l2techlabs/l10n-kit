# L10nKit build plan

Status: architecture locked on 2026-12-06. Steps 0–6 implemented on 2026-12-06 (see the decision log); the owner-run manual gates in Steps 3–6 are still open. This file is the single source of truth for building v0.1.

## How to use this plan

1. Read sections 1 to 9 once. They are the spec.
2. Do the steps in section 10 in order. Each step ends with a "Done when" gate. Do not start the next step until the gate passes.
3. If a task conflicts with the spec, the spec wins. If the spec is silent, pick the simplest option and add a line to the decision log (section 15).
4. **Verify** marks a fact that was not checked against current documentation. Check it before relying on it.
5. **Confirm** marks a decision that belongs to the project owner. Ask, do not guess.
6. Build nothing from section 13 (Later).
7. Section 14 lists decisions that were added while writing this plan. The owner may veto any of them, so read it before Step 1.

Suggested prompt for a new session: `Read PLAN.md, then execute Step 0 and stop.`

---

## 1. Product and hard constraints

L10nKit (`l10n-kit`) is a free, open-source, local-first desktop localization manager: an offline alternative to POEditor and Lokalise, aimed first at mobile teams (iOS, Android, Flutter, Kotlin Multiplatform).

These constraints are never traded away:

1. No server, no accounts, no hosted service, no paid dependency. Users own all their data.
2. Tauri v2 (Rust) + React/TypeScript + local SQLite.
3. Collaboration happens only through a folder the user chooses (Google Drive, OneDrive, Dropbox, Git). SQLite never lives in that folder.
4. AI is bring-your-own-key: HTTPS straight from Rust to the provider. API keys live only in the OS keychain, never in project files, logs or the webview.
5. Exports happen only for the platforms the user selects.
6. Builds are unsigned (no paid Apple or Microsoft signing). Trust comes from the evidence described in section 11.
7. The app makes network requests only to the AI provider the user configured and to GitHub Releases for update checks. No telemetry.

## 2. Locked decisions

| Area | Decision |
|---|---|
| Frontend | React + TypeScript + Vite, TanStack Virtual/Table, shadcn/ui (Tailwind), CodeMirror 6 for the translation editor |
| Main screen | Locale-focused table (`key`, `source`, one target locale) plus an inspector showing all locales, plurals, context and history. No keys × locales matrix |
| Scale target | 50,000 keys × 30 locales. SQLite does filtering, sorting and search; the UI fetches visible rows only |
| Desktop platforms | macOS and Windows are tier 1; Linux is best-effort |
| Source of truth | L10nKit's own project store. Platform files are imports and exports, never edited in place |
| Sync | Per-device, write-once change log in the project folder. No file ever has two writers |
| Conflicts | When two people edit the same cell, the later edit shows, the cell gets a `conflict` badge, and the other version is one click away. Never blocked, never silently resolved |
| Keys | Namespaces, stable internal key ids, and renames that keep translations and history |
| Projects | One project can feed several platforms. Placeholders are stored in a neutral form and converted per platform |
| Export | An explicit action. The user ticks the platforms to export. No automatic export |
| v0.1 formats | iOS `.xcstrings`, Android `strings.xml`, KMP Compose Multiplatform resources, Flutter `.arb`, JSON (nested and flat) |
| AI in v0.1 | One OpenAI-compatible adapter (OpenAI, OpenRouter, Ollama). Output lands as `ai_draft` |
| Audience for v0.1 | Solo developers. Team sync ships but is labelled experimental |
| Release | Unsigned builds, MeezKit trust setup, in-app auto-update |

v0.1 is done when one real app's strings go through import, AI translation, review and export, on two machines sharing a Google Drive folder.

## 3. Architecture

```
apps/desktop/src          React UI: renders, never owns data
      |  typed IPC (commands + events), visible rows only
apps/desktop/src-tauri    thin shell: commands, keychain, folder watcher, dialogs, updater
      |
crates/core               model, change log, merge, SQLite index, undo   (no Tauri, no network)
crates/formats            xcstrings, android/compose xml, arb, json; placeholder and plural conversion
crates/ai                 provider trait, OpenAI-compatible adapter, prompt building, output checks
      |  files
<Name>.l10nkit/           project folder inside the user's Drive / OneDrive / Dropbox / Git
```

Rules:

- `core`, `formats` and `ai` compile and test without Tauri. `formats` and `ai` may depend on `core` for model types only.
- All file and network I/O happens in Rust. The webview gets no file-system, shell or HTTP access.

Where state lives:

| State | Location | Synced |
|---|---|---|
| Translations, keys, locales, glossary, shared settings, history | Change log in the project folder | Yes |
| SQLite index (rebuildable), undo stack, edits not yet flushed | App-data directory | No |
| Export destinations, AI provider profiles, author name, UI preferences | App-data directory | No |
| API keys | OS keychain | No |

Terms used below:

| Term | Meaning |
|---|---|
| Namespace | One logical string table. It maps to one file per platform (for example `Localizable.xcstrings`, `strings.xml`) |
| Key | One translatable string, identified by a stable id |
| Cell | One key in one locale |
| Version | One record in the change log: a new state of one entity |
| Head | A version that no other known version has replaced |
| Device | One installation of the app. Each device writes only its own change files |

## 4. Change-log format v1

### Folder layout

```
<Name>.l10nkit/
  project.json                          written once at creation, never modified
  changes/<device-id>/<stamp>.jsonl     written once by that device, never modified
```

- `project.json` is `{"l10nkit":1,"project_id":"<random id>"}`.
- `device-id` is 12 random lowercase base32 characters, generated once per installation and stored in the app-data directory.
- `stamp` is 16 lowercase hex characters: 48 bits of Unix milliseconds followed by a 16-bit counter. It comes from a per-device clock that never goes backwards: `max(wall clock, last stamp + 1)`. On startup the clock starts from `max(wall clock, greatest stamp this device has ever written)`. Stamps from other devices never move the local clock.
- A version id is `<stamp>-<device-id>`. Comparing ids as strings orders them by time, then by device.
- File and directory names use only `0-9`, `a-z`, `.` and `-`, so they are safe on Windows, OneDrive and case-insensitive file systems.

### Change files

A change file is UTF-8 with LF line endings and one JSON object per line:

1. Header: `{"l10nkit":1,"device":"<device-id>","author":"<display name>","app":"<app version>"}`
2. Records, one per line.
3. Footer: `{"end":true,"count":<number of records>}`

Writing: write to `.<stamp>.tmp` in the same directory, fsync, then rename to `<stamp>.jsonl`. Never modify a file after the rename. Readers ignore every name that does not match `*.jsonl`. A file without a valid footer is incomplete (still syncing): skip it and try again on the next scan.

### Records

Every record is one new version of one entity. Common fields: `t` (type), `id` (version id), `parents` (ids of the versions this one replaces; `[]` for the first version).

| `t` | Entity identity | Other fields |
|---|---|---|
| `ns` | `ns` | `name`, `del` |
| `key` | `key` | `ns`, `name`, `desc`, `pos`, `placeholders`, `platforms`, `names`, `translate`, `extra`, `del` |
| `cell` | `key` + `loc` | `value`, `status`, `src`, `extra` |
| `locale` | `loc` | `del` |
| `glossary` | `gid` | `source`, `targets`, `note`, `dnt`, `del` |
| `setting` | `name` | `value` |

Example:

```json
{"t":"cell","id":"0193a5c2f1e80000-k3f9x2m7q1ab","parents":["0193a5c2e0010000-k3f9x2m7q1ab"],"key":"5f2c…","loc":"fr","value":"Accueil","status":"ai_draft","src":"9a41c0de77b2f310"}
```

Field notes:

- **Ids.** `ns` is the first 16 bytes of SHA-256(`"ns\0" + original name`) in hex. `key` is the first 16 bytes of SHA-256(`ns id + "\0" + original name`) in hex. Two devices that create the same key independently get the same id, so parallel imports converge instead of duplicating. Renaming changes `name` only, never the id. If a new key's id is already taken by a key that was renamed since, append `"\0" + n` (n = 1, 2, …) to the hash input until the id is unused.
- **`loc`** is canonical BCP 47 (`pt-BR`, `zh-Hans`).
- **`pos`** is an integer order hint inside the namespace (import order × 1024; new keys go last). Exports keep this order so diffs stay small.
- **`platforms`** is an optional list from `ios`, `android`, `kmp`, `flutter`, `json`. Absent means all. Importing from a platform adds that platform.
- **`names`** holds optional per-platform key names, for example `{"android":"welcome_back"}`.
- **`translate`** is `false` for strings that must not be translated (Android `translatable="false"`, xcstrings `shouldTranslate: false`). Default `true`.
- **`status`** is `ai_draft`, `translated` or `reviewed`. Source-locale cells use `translated`.
- **`src`** is the first 8 bytes (hex) of SHA-256 over the source value at the moment the translation was written, serialized as JSON with sorted object keys and no whitespace. `null` means unknown. Source-locale cells have no `src`.
- **`extra`** is per-format passthrough, for example `{"xcstrings":{…}}`, used to round-trip fields L10nKit does not model.
- **`del: true`** hides the entity. History stays. A deleted key hides its cells.
- **Glossary.** `source` is the term in the source locale, `targets` maps locale to translation, `dnt` means "do not translate".
- **Settings** in v0.1: `source_locale`, `ai_instructions`, `export_options` (format options only, never paths).

### Compatibility and trust

- Adding record types or optional fields does not change the format number. Readers ignore unknown record types and unknown fields.
- Changing the meaning of anything that exists bumps `l10nkit`. An app that sees a larger number than it supports opens the project read-only and asks the user to update.
- Change files come from other people's machines. Cap line length (1 MB) and file size, validate ids and locale codes, never use a value from a record as a file path, and render all text as text.
- Authorship is not authenticated. Whoever can write to the shared folder can write anything; the folder's sharing settings are the access control.

## 5. Merge rules

The project state is a pure function of the set of records. It does not depend on arrival order and tolerates duplicates. Records may arrive before the records they refer to; never reject or drop them.

For each entity:

1. Heads are the versions that no other known version lists in `parents`.
2. The current version is the head with the greatest id.
3. A cell is in `conflict` when its heads have more than one distinct `value`.
4. Every local edit, including "use this version" in the conflict picker, writes a new version whose `parents` are all current heads. That resolves the conflict.
5. For entities other than cells, the head with the greatest id wins as a whole. No badge in v0.1.

Computed, never stored:

| Flag | Rule |
|---|---|
| `missing` | The key is not deleted, has `translate` true, the locale is in the project, and the cell is absent or empty |
| `outdated` | The cell's `src` differs from the hash of the current source value, or is `null` (non-source locales only) |
| `conflict` | Rule 3 |

Duplicate names: two key ids with the same name in one namespace can appear after a concurrent rename and create. Show both with a "duplicate name" warning. Export writes the smaller id and reports the other as skipped.

## 6. Local SQLite index

One database per project at `<app-data>/projects/<project_id>.sqlite`. WAL mode. All writes go through one connection; reads use separate connections.

| Table | Holds |
|---|---|
| `version` | Every record seen: id (primary key), type, entity key, body JSON, device, `pending` flag |
| `version_parent` | (child, parent), indexed by parent, to compute heads |
| `key`, `namespace`, `locale`, `glossary`, `setting` | The current version of each entity |
| `cell` | The current version per (key, loc): value, status, `src`, conflict flag, head id. The grid queries this table |
| `search` | FTS5 with the trigram tokenizer over key names, descriptions and cell text |
| `change_file` | (device, name) of every ingested file |
| `undo` | Local undo/redo stack |
| `meta` | Schema version, clock state |

Rules:

- Ingest one change file per transaction: insert versions with `INSERT OR IGNORE`, recompute heads for the entities touched, update the current-version tables and `search`, then record the file.
- The index is disposable. Deleting it and re-ingesting the folder must reproduce the same state, apart from undo history.
- A local edit writes its version with `pending = 1` and updates the current-version tables in one transaction, so the UI is instant. Pending versions are flushed to a new change file after 5 s without edits, at most 60 s after the first pending edit, when the window loses focus, on quit, and right after bulk operations. On startup, flush anything still pending.
- Scan for new change files on folder-watch events, on window focus, and every 30 s. Cloud mounts do not always send events.
- Search queries shorter than 3 characters cannot use the trigram index. Fall back to `LIKE` and measure both on the large fixture.

## 7. Values, placeholders, formats and export

### 7.1 Value

| Kind | Shape |
|---|---|
| Text | A JSON string with neutral placeholders: `"Hello {name}"`. `{{` and `}}` are literal braces. Nothing else is special |
| Plural | `{"plural":{"one":"{count} item","other":"{count} items"},"arg":"count"}`. Keys are the CLDR categories `zero one two few many other`, plus the exact selectors `=0 =1 =2` when the source format had them. `arg` names the placeholder that selects the form (default `count`) |
| Raw | `{"raw":{"format":"xcstrings","data":…}}` for anything not modelled: device variants, substitutions, nested ICU, string arrays |

Raw values are shown read-only, exported unchanged to their own format, and reported as "cannot export" for every other platform. A round trip must never lose data.

### 7.2 Placeholder table (on the key)

An ordered list such as `[{"name":"userName","type":"string","spec":{"ios":"%@","android":"%1$s"}}]`.

- `type` is `string`, `int`, `float` or `other`. The order is the argument position.
- `spec` keeps the exact original specifier per platform (`%lld` versus `%d`, `%.2f`), so round trips are byte-exact.
- Importing from printf-style formats names placeholders `arg1`, `arg2`, … and names a plural count `count`. Importing from ARB keeps the ICU names and the ARB placeholder metadata.
- Defaults when exporting to a platform that was never imported: string becomes `%@` (iOS) or `%s` (Android, KMP); int becomes `%lld` or `%d`; float becomes `%f`. Use positional specifiers (`%1$@`, `%1$s`) when there are two or more placeholders or when a translation reorders them.
- A translation must use exactly the source's set of placeholders. That is the "placeholder mismatch" check.

### 7.3 Platform rules

| Platform | Files | Rules |
|---|---|---|
| iOS | `<Namespace>.xcstrings`, all locales in one file | Match Xcode's JSON layout exactly (2-space indent, `" : "` separators, sorted keys). The source value may be the key itself. `comment` maps to `desc`. Import: state `translated` becomes `translated`; `needs_review` becomes `translated` with `src: null`, so it shows as outdated. Export: `translated` and `reviewed` become `translated`; `ai_draft` and outdated cells become `needs_review`. Unknown fields go to `extra` |
| Android | `values[-qualifier]/<namespace>.xml` | `<string>` and `<plurals>` are modelled; `<string-array>` is raw. Android escaping, XML entities, CDATA and inline markup are preserved through `extra` hints. A comment directly before an element maps to `desc`. Locale to qualifier: `pt-BR` is `pt-rBR`, script tags use `b+sr+Latn`; the legacy codes `iw`, `in`, `ji` are accepted on import |
| KMP | `composeResources/values[-qualifier]/<namespace>.xml` | The Android adapter with a `compose` dialect for escaping and qualifiers. **Verify** the differences against JetBrains' Compose Multiplatform resources documentation |
| Flutter | `<namespace>_<locale>.arb` | `@@locale`; `@key` metadata (description, placeholders) only in the source-locale file; ICU placeholders `{name}`; a single top-level plural maps to a plural value; nested or complex ICU is raw. `pt-BR` is written `pt_BR` |
| JSON | `<locale>.json` for the single default namespace (`messages`), otherwise `<locale>/<namespace>.json` | Options: nested (split names on `.`) or flat, indent. Placeholders stay `{name}`. Plurals are written as one ICU string |
| Web (i18next) | Same layout as JSON; a single namespace exports as `<locale>/translation.json` (i18next's `locales/<lng>/<ns>.json`) | Shares JSON's layout code and options; only the string dialect differs. `{{name}}` is `{name}`; other braces are literal. Formatted (`{{n, number}}`) or unescaped (`{{- x}}`) interpolation and dotted paths are raw (format `web`); `$t(…)` nesting is plain text. Plurals are sibling keys `<base>_zero…_other`, grouped into one plural (`arg` `count`) when `<base>_other` exists, `<base>` itself does not, and every form is modelled; `_ordinal_*` keys stay plain. `_zero` follows the locale (i18next picks suffixes with `Intl.PluralRules`): it is the CLDR `zero` form where the locale has that category (ar, lv, cy), otherwise the exact `=0`; export writes the same way and reports `zero` or `=0` it cannot say there. Export writes the forms in CLDR order; `=1`/`=2` are dropped with a warning; a plural selected by another argument is rewritten to `{{count}}` with a warning; a plain key named like a plural's expansion is a name collision |
| Spreadsheet (CSV/Excel) | `strings.xlsx` or `strings.csv` (export option, default XLSX); import reads one picked `.csv`, `.xlsx`, `.xls` or `.ods` file | A hand-off for translators, not an app platform: a key's platform scope and per-platform names never apply; key names are always the canonical name. Columns `namespace`, `key`, `plural`, `description`, then one per locale (source first, then sorted). Headers are case-insensitive and canonicalised (`pt_BR` is `pt-BR`); `key` and one locale column are required; unknown or invalid columns are skipped with a warning; a missing namespace is the file stem. Cells hold neutral text; an empty cell is no value. A plural is one row per form: the union of its forms and every CLDR category the exported locales need. Raw values are skipped; non-translatable keys keep only their source cell, and their translations are ignored on import. Import keeps the key's plural argument, placeholder table and translate flag. CSV: UTF-8 with BOM, CRLF, RFC 4180, delimiter sniffed on import, formula cells guarded with a leading `'` |

### 7.4 Key names per platform

Default transform: iOS, JSON, Web and Spreadsheet use the name as is (the spreadsheet ignores overrides too); Android and KMP use a `snake_case` identifier; Flutter uses a `lowerCamelCase` identifier. An entry in `names` wins over the transform. If a name cannot be made valid, or two keys collide after the transform, the export preview lists them as errors and those keys are not written. Never merge or rename silently.

### 7.5 Import

Pick a platform and files, parse, show a preview (new keys, changed values, new locales), then apply as one batch: one change file, one undo group. Match existing keys by `names[platform]`, then exact name, then transformed name. Import never deletes keys that are missing from the file.

### 7.6 Export

Export is an explicit action and never runs on its own.

1. The dialog lists iOS, Android, KMP, Flutter, JSON, Web (i18next) and Spreadsheet with checkboxes. Nothing is ticked for a new project; the last selection is remembered per project.
2. Per ticked platform: destination folder (remembered per machine), locales, format options (the shared `export_options`), and whether to include `ai_draft` cells.
3. A preview shows the files to be written and every warning: strings that cannot convert, name errors, raw values.
4. Files are written with temp-file-then-rename.
5. If a destination file contains keys the project does not know, stop and offer: import first, overwrite, or cancel.

Destination paths are local settings and are never synced. A shared project must not be able to make anyone's app write outside folders that person chose.

## 8. AI translation

- A provider trait (`translate(request) -> results`) so native Gemini and Anthropic adapters can be added later.
- v0.1 adapter: OpenAI-compatible chat completions (`POST {base_url}/chat/completions`). Presets: OpenAI, OpenRouter, Ollama (`http://localhost:11434/v1`, no key). The model is free text; do not hardcode model lists.
- Provider profiles (name, base URL, model) are local settings. The key is stored with the `keyring` crate, read by the shell and passed to `ai` per request. The UI only learns "key set" or "not set". Never log request headers. **Verify** the current `keyring` API.
- "Translate missing" for a locale or a selection: chunks of about 30 strings, at most 4 concurrent requests, cancelable, retry with backoff on 429 and 5xx, progress events.
- The prompt carries: source and target locale, the shared `ai_instructions`, glossary entries whose source term occurs in the chunk (including do-not-translate terms), and per string its id, source text, description and the plural categories the target locale requires (from CLDR, for example ICU4X `icu_plurals`).
- Ask for JSON keyed by id and parse leniently (code fences, stray text). Treat output as untrusted: it must be non-empty, use the same placeholder set, and contain the required plural categories. Retry failures once, then leave the cell missing and report it.
- Accepted results are written as `ai_draft` with `src` set, as one undo group. Nothing AI-generated is ever marked `reviewed` automatically.
- Tests use a mock HTTP server. CI never calls a real provider.

## 9. Desktop app

### Shell

- Commands are typed, with TypeScript types generated from Rust. **Verify** that `tauri-specta` works with the current Tauri v2; otherwise use `ts-rs`.
- Command groups: project (create, open, recent); rows query (namespace, target locale, filters, search, sort, offset, limit, returning rows and a total); key detail (all locales, history, conflict versions); edits (cell value and status, resolve conflict, key add/rename/delete, locale add/remove); undo/redo; import (preview, apply); export (preview, apply); AI (profiles, set/delete key, translate, cancel); glossary; settings.
- Events: `project-changed` (the UI refetches visible rows), `ai-progress`, `sync-status`.
- Capabilities: core defaults, dialog, updater, and process (for relaunch). No file-system, shell or HTTP plugins for the webview. Strict CSP with no remote origins.

### UI

- Layout: sidebar (namespaces, locales with progress), table (key, source, target), inspector (all locales, plural editor, description, placeholders, platforms and names, history, conflict picker), toolbar (search; filters for missing, AI draft, outdated, conflict, reviewed; Import, Export, Translate).
- Table: TanStack Virtual, fixed row height with clamped text, pages of about 200 rows cached per filter and sort, refetched on `project-changed`.
- Editor: one CodeMirror 6 instance. Placeholders render as atomic chips. `dir="auto"` for right-to-left text. Must work with IME input.
- Keyboard: Enter edits, Esc cancels, Tab saves and moves on, Cmd/Ctrl+Enter saves, marks reviewed and moves on, Cmd/Ctrl+Z and Shift+Cmd/Ctrl+Z undo and redo.
- Undo is app-level. It writes a new version restoring the previous value, and only if the entity's current version is still the one that edit created; otherwise the entry is dropped. A bulk operation is one group. History lasts for the session.
- First run asks for the author's display name.
- The app's own UI is English only in v0.1.

Performance targets on the 50,000 × 30 fixture. Measure them and record the results in the decision log:

| Target | Value |
|---|---|
| Scrolling | No blank rows for longer than 100 ms |
| Filter or search | Under 150 ms |
| Open an indexed project | Under 2 s |
| Full re-index from change files | Under 30 s |

## 10. Build steps

### Step 0: Scaffold

Tasks:

1. `git init`. Cargo workspace with `crates/core`, `crates/formats`, `crates/ai`. `apps/desktop` from the current `create-tauri-app` (React + TypeScript + Vite), using npm to match MeezKit's workflows.
2. Tooling: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, ESLint, `tsc --noEmit`, Vitest. One `ci.yml` that runs them.
3. LICENSE, README stub, `CHANGELOG.md`, `.gitignore`.
4. **Confirm** with the owner: MIT license, GitHub repository `l2techlabs/l10n-kit`, app id `com.l2techlabs.l10nkit`, product name `L10nKit`. These are inferred from MeezKit.

Done when: `cargo test` and `npm run build` pass locally and in CI, and `npm run tauri dev` opens an empty window.

### Step 1: Core

Tasks:

1. Model types, the stamp clock, the change-file writer and reader (header, footer, temp-then-rename).
2. SQLite schema, ingest, and the merge rules from section 5.
3. Local edit API (edit cell, set status, resolve conflict, key, locale and namespace operations) with pending-then-flush.
4. Rebuild the index from a folder. Undo.
5. A fixture generator that writes a project of N keys × M locales.

Tests:

- Convergence (property test): several simulated devices make random edits; change files are delivered partially, reordered and duplicated; after full delivery every device has an identical state, equal to a naive fold over all records.
- Rebuild equivalence: delete the index, re-ingest, same state.
- A crash between flush steps loses nothing; duplicates are harmless.
- An incomplete file is skipped, then ingested once complete.

Done when: all tests pass with at least 1,000 property-test cases in CI, and re-indexing the 50,000 × 30 fixture is measured.

### Step 2: Formats

Order: xcstrings, Android XML (with the `compose` dialect), ARB, JSON.

Tasks:

1. Per format: parser to model, model to writer, placeholder conversion, plural conversion, `extra` passthrough, locale code mapping.
2. Key-name transforms and collision detection, import matching, export preview with warnings.
3. Fixtures in `fixtures/<format>/`. **Confirm**: ask the owner for sample files from their apps. A file generated by Xcode is required for the byte-exact xcstrings test. Without samples, create minimal ones with the official tools.

Tests:

- Import then export is byte-identical for every fixture.
- Cross-platform tables: `%@`, `%1$s` and `{name}` convert both ways; plurals convert across all formats.
- Parsers never panic on arbitrary bytes (property test).

Done when: every fixture round-trips byte-identically, and a project imported from one platform exports to the others with every non-convertible string reported.

### Step 3: App

Tasks:

1. Shell commands and events.
2. Create and open projects; table, inspector, editing, undo; search and filters.
3. Import and export dialogs. First-run author name.

Done when: this manual checklist passes: create a project, import a fixture, edit, undo and redo, filter, search, export to selected platforms. The performance targets in section 9 are measured on the large fixture and recorded.

### Step 4: AI

Tasks:

1. Provider profiles and keychain storage.
2. Adapter, batching, cancel, retry.
3. Prompt builder and output checks.
4. "Translate missing" flow and review shortcuts.
5. Glossary screens and the `ai_instructions` setting.

Done when: with a real key (the owner runs this) and with Ollama, "Translate missing" fills a locale with `ai_draft` cells; a mismatched placeholder is rejected in a mock-server test; the key never appears in logs, IPC payloads or project files (checked by a test that searches for it).

### Step 5: Sync on real drives

Tasks:

1. Folder watcher plus rescan on focus and every 30 s. Sync status in the UI.
2. Conflict badge and picker. Read-only mode for a newer format number.
3. Own-file coalescing: at startup, if this device has more than 50 change files, write one new file containing all their record lines copied byte for byte, then delete the originals. Never touch another device's files.
4. An "experimental" label when a project folder is shared.

Manual test matrix (the owner runs this), on two machines with Google Drive first, then OneDrive and Dropbox if available:

- Simultaneous edits to different cells.
- Simultaneous edits to the same cell: both machines show the conflict badge and the same current value.
- Offline edits on both machines, then reconnect.
- A new machine joins and builds its index from the folder.
- Kill the app in the middle of editing.

Done when: every scenario converges to the same state on both machines, no edit is lost, and the cloud client creates no conflicted-copy files.

### Step 6: Ship

Tasks: everything in section 11.

Done when: a tagged release publishes installers, checksums, the attestation and VirusTotal links after approval; a fresh macOS machine and a fresh Windows machine can install by following the README; an in-app update from one version to the next works on both; and keychain behaviour after an update is tested and documented.

## 11. Release and trust setup (ported from MeezKit)

Source project: `/Users/lesterlopez/Developer/Personal/Projects/l2techlabs/meezkit` (Electron). Never open `meezkit/.secrets/` or the sibling `Keys/` folder: they hold private keys.

| MeezKit file | Action for L10nKit |
|---|---|
| `.github/workflows/release.yml` | Port. Keep the two-job shape (matrix build, then a `publish` job gated by the `release` environment), the permissions, the pinned action SHAs, the tag-matches-version check, the CHANGELOG check, checksums, `attest-build-provenance`, the attached `.intoto.jsonl`, and the VirusTotal step. Replace electron-builder with `tauri build` |
| `scripts/virustotal.mjs`, `scripts/release-notes.mjs` | Copy as is |
| `scripts/sign-checksums.mjs`, `src/main/updater.ts`, `src/main/updateSignature.ts` | Not needed. Tauri's updater plugin verifies a signature on every update |
| `.github/workflows/scorecard.yml` | Copy |
| `.github/workflows/codeql.yml` | Copy and add Rust. **Verify** CodeQL's Rust support |
| `.github/dependabot.yml` | Copy and add the `cargo` ecosystem |
| `SECURITY.md`; README sections "Is MeezKit safe" and "Opening an unsigned build"; badges | Adapt the wording |
| `package.json` `build.mac.identity: "-"` | Set `bundle.macOS.signingIdentity: "-"` in `tauri.conf.json`: ad-hoc signed, not notarized |

Updater:

- Use `tauri-plugin-updater`, with the public key in `tauri.conf.json` and the endpoint pointing at `latest.json` on the latest GitHub release.
- The owner generates the key pair (`tauri signer generate`) and stores the private key only as a secret of the `release` environment. The executing session must never print, read or commit a private key.
- Sign update artifacts in the `publish` job, after approval, with `tauri signer sign`, and build `latest.json` there, so the key is never available to the build job. **Verify** that signatures made after the build are accepted by the plugin.

Manual GitHub setup by the owner: a `release` environment with a required reviewer; the secrets `TAURI_SIGNING_PRIVATE_KEY`, its password and `VT_API_KEY`; a tag rule for `v*`; branch protection on `main`; private vulnerability reporting; secret scanning with push protection; registration on bestpractices.dev.

Test before the first release:

1. The Tauri updater on an ad-hoc-signed macOS build: the update installs and relaunches without a Gatekeeper prompt.
2. Keychain after an update. An ad-hoc signature changes with every build, so macOS may ask again for access to the stored API key. Record what happens. If it prompts on every update, document it in the README and investigate a free stable identity such as a self-signed certificate. Whether that helps is unverified.
3. The Windows SmartScreen flow matches the README text.

## 12. Risks to verify

| Risk | When |
|---|---|
| xcstrings layout and key ordering for a byte-identical round trip; needs a real Xcode-generated file | Step 2 |
| Compose Multiplatform resources: escaping and qualifier differences from Android | Step 2 |
| Size of the FTS5 trigram index at 50,000 × 30. If it is too large, use `detail=none` with `LIKE`, or index only the source and active locale | Step 1 |
| Typed IPC tool for Tauri v2 (`tauri-specta` or `ts-rs`) | Step 3 |
| Current `keyring` crate API | Step 4 |
| Cloud clients: missing file events on streaming mounts, slow first sync with many small files | Step 5 |
| Tauri updater with ad-hoc signing; signing in the publish job; keychain prompts after updates | Step 6 |
| CodeQL Rust support | Step 6 |
| Table scrolling on Linux's WebKitGTK (best-effort only) | Step 3 |

## 13. Later (not in v0.1)

- Native Gemini and Anthropic adapters, translation memory, cost estimates.
- Key tree view, keys × locales matrix, find and replace, comments, screenshots.
- History compaction and checkpoints, presence, field-level merge for key metadata, smarter merging of review-only changes, undo history across restarts.
- `.po`/`.pot`, `.yaml`, legacy `.strings`/`.stringsdict`, moko-resources.
- Automatic export, deleting keys missing from an import, an assistant for linking keys across platforms.
- Length and punctuation checks, pseudo-locale.
- A CLI for CI, Linux polish, translating the app's own UI.

## 14. Decisions added while writing this plan

The owner agreed to sections 1 to 3 in conversation. The items below were added or assumed afterwards. Veto any of them before Step 1.

Told to the owner, not yet explicitly confirmed:

1. Auto-update is part of v0.1 (Tauri updater).
2. No automatic export; the export selection and destinations are remembered.
3. iOS means `.xcstrings` only. KMP means Compose Multiplatform resources.

New in this plan:

4. `src` is a hash of the source value, not a version id. This avoids false "outdated" flags when the source is re-saved unchanged.
5. Keys carry `pos` (file order), `platforms` (per-key platform scope), `names` (per-platform key names) and `translate` (do-not-translate).
6. Change files end with a footer line so partially synced files are detected.
7. A device coalesces its own change files in v0.1 (Step 5), to keep the folder small.
8. Export stops when the destination has keys the project does not know (import first, overwrite, or cancel).
9. xcstrings `needs_review` is imported as "outdated", not as a fourth stored status.
10. KMP is its own entry in the export dialog and shares the Android adapter.
11. Merging is the simple rule in section 5. A review click made at the same time as an edit shows as a conflict.
12. npm, MIT, the repository name and the app id are inferred from MeezKit.

## 15. Decision log

Append one line per decision made during the build.

| Date | Step | Decision | Why |
|---|---|---|---|
| 2026-12-06 | 0 | Executed the inferred defaults from section 4 of Step 0 (MIT, `l2techlabs/l10n-kit`, `com.l2techlabs.l10nkit`, `L10nKit`) and the section 14 items as written | Owner asked to execute the whole plan; any can still be changed before the first release |
| 2026-12-06 | 0 | Root `package.json` is an npm workspace over `apps/desktop`; versions in `package.json`, `apps/desktop/package.json` and `Cargo.toml` are checked together by `scripts/check-version.mjs`; `tauri.conf.json` reads its version from `apps/desktop/package.json` | One tag check covers every manifest |
| 2026-12-06 | 0 | Rust toolchain installed with rustup (`--no-modify-path`); shells need `source ~/.cargo/env` | Rust was not installed on the build machine |
| 2026-12-06 | 1 | Device ids use the RFC 4648 base32 alphabet (`a-z`, `2-7`). The section 4 example `k3f9x2m7q1ab` is not valid base32 | Spec says base32; tests use valid ids |
| 2026-12-06 | 1 | A record whose version id names another device than the folder it sits in is rejected | Otherwise two bodies could share one id and merging would depend on arrival order |
| 2026-12-06 | 1 | No `version_parent` table: heads are computed in memory from all versions of the entity (indexed by entity) | Simpler and faster; same result |
| 2026-12-06 | 1 | Undo/redo history is kept in memory, not in an `undo` table | Plan says history lasts for the session; same behaviour, less code |
| 2026-12-06 | 1 | Several edits of one entity in one batch chain onto each other and form one undo entry | Undo of a batch must restore the state before the batch |
| 2026-12-06 | 1 | First index build of a project runs with `synchronous=OFF`, then checkpoints | Bulk load of a disposable index; a crash mid-build is completed by the next scan |
| 2026-12-06 | 1 | Dropped the FTS5 trigram index; search is `LIKE` over key name, description, source and target text | Measured: FTS5 made re-indexing 77 s (it flushes on every statement savepoint) and `LIKE` already meets the 150 ms target |
| 2026-12-06 | 1 | Measured on the 50,000 × 30 fixture (M-series Mac, release build): full re-index 18.0 s; open indexed project + first page 0.69 s; page at offset 40,000 44 ms; filter missing 51 ms, outdated 74 ms, ai_draft+conflict 22 ms; sort by name 15 ms; search 59–111 ms (no match: 103 ms); single edit 0.13 ms; index 1.0 GB | All section 9 targets met. Locale progress stats take 2.3 s: the UI loads them lazily and never blocks on them |
| 2026-12-06 | 1 | Convergence property test: 3 devices, up to 40 random ops (edits, clears, add/rename/delete key, status, resolve, undo, redo, flush, coalesce, partial/reordered delivery); 1,000 cases pass in 58 s | Step 1 gate |
| 2026-12-06 | 2 | Formats crate API adds `Entry.names` (per-platform name overrides) and `JSON_DEFAULT_NAMESPACE = "messages"`; byte-exact round trips keep the original text in `extra` hints while the value is unchanged | Needed for byte-identical round trips |
| 2026-12-06 | 2 | The iOS fixture is written by Xcode 16.4 (`swiftc -emit-localized-strings` + `xcstringstool sync`); Android, KMP, Flutter and JSON fixtures are hand-written (Android ones compile with aapt2). No owner samples yet | Confirm item: send real files from your apps to extend `fixtures/` |
| 2026-12-06 | 2 | Compose Multiplatform differences checked against JetBrains docs and plugin source: only `\n`, `\t`, `\uXXXX`, `\\` escapes; quotes/`@`/`?` unescaped; arguments only `%N$s`/`%N$d` (floats become `%N$s`); same qualifiers as Android but `he`/`id`/`yi` instead of `iw`/`in`/`ji` | Verify item in 7.3 |
| 2026-12-06 | 2 | Namespaces carry optional `files` (platform → file stem) and `extra` (platform → file-level passthrough). Import matches a catalog to a namespace by `files[platform]`, then name, then the only namespace if there is one | iOS `Localizable` and Android `strings` are the same table; additive optional fields, format stays 1 |
| 2026-12-06 | 2 | Import merges placeholder specifiers when neutral names agree by position; otherwise the imported table replaces ours | Linking differently named placeholders across platforms is in Later |
| 2026-12-06 | 2 | Export always includes the source locale | Mobile platforms need the default strings |
| 2026-12-06 | 3 | `tauri-specta 2.0.0-rc.29` + `specta 2.0.0-rc.28` + `specta-typescript 0.0.15` work with Tauri 2; pinned exactly, Dependabot ignores them. 64-bit integers are exported as `number`, JSON passthrough as `unknown`, core `Value` as `CellValue` | Verify item; bindings regenerate with `cargo test -p l10nkit export_bindings`, CI fails if stale |
| 2026-12-06 | 3 | Import→store→export of every fixture is byte-identical through the app, re-import yields zero edits, and every platform exports to every other one (test `bridge::roundtrip`) | Step 2 and Step 3 export gate |
| 2026-12-06 | 4 | `keyring` 4.2 with the `v1` feature: `Entry::new(service, user)`, `set_password`/`get_password`/`delete_credential`, `Error::NoEntry`. "Key set" is tracked in settings so listing profiles never reads the keychain | Verify item; avoids keychain prompts |
| 2026-12-06 | 4 | AI: `response_format: json_object` only for the OpenAI preset; no `temperature`; 120 s request timeout; retries only on 429/5xx | Not every OpenAI-compatible server supports JSON mode; reasoning models reject custom temperature |
| 2026-12-06 | 4 | Test `translate_missing_writes_drafts_and_never_leaks_the_key` (mock server) checks ai_draft results, placeholder-mismatch rejection, and that the key is absent from every project and app-data file, IPC payloads and Debug output | Step 4 gate (real-key and Ollama runs remain for the owner) |
| 2026-12-06 | 6 | CodeQL analyses `rust` with build-mode none | Verified: Rust is GA in CodeQL since Oct 2025 |
| 2026-12-06 | 6 | Updater: `createUpdaterArtifacts` is off; the build job tars the macOS `.app`; the publish job signs `.app.tar.gz`, `Setup.exe` and `.AppImage` with `tauri signer sign --app-version` and writes `latest.json` (`scripts/latest-json.mjs`); `requireSignedVersion` is on. `pubkey` is empty until the owner generates the key pair (docs/RELEASING.md) | Keeps the private key out of the build job; version-bound signatures block downgrade attacks |
| 2026-12-07 | 3 | Import dialog offers "Download template": sample files per platform written by the real exporter (plain string, placeholder, plural, non-translatable) plus a README on where the files go, saved to a new folder the user picks | Owner request; templates cannot drift from what import accepts, a test imports every template with zero warnings |
| 2026-12-06 | 6 | GitHub set up by Claude on the owner's request: public repo `l2techlabs/l10n-kit` (origin added, nothing pushed); `release` environment (reviewer `lstrlpz`, deploys from `main` and `v*` tags) with `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, `VT_API_KEY` (same key as MeezKit); rulesets "Protect main" and "Release tags"; private vulnerability reporting, secret scanning + push protection, Dependabot security updates. Updater key pair generated locally; key, public key and password live in the git-ignored `.secrets/` folder (`l10nkit-updater.key`, `.key.pub`, `.password`; never read or printed), password also in the macOS Keychain ("L10nKit updater signing key password"); `pubkey` set in `tauri.conf.json` | Mirrors MeezKit's settings. Owner must back up the key file and password: losing them means existing installs can't receive updates |
| 2026-12-06 | 6 | OpenSSF Best Practices project 17553 registered and filled by Claude (owner logged in): passing, 55 Met, 4 N/A, `test_most` Unmet (UI coverage not measured). Added CONTRIBUTING.md, CODE_OF_CONDUCT.md, issue and PR templates; badge in README and SECURITY.md | Several answers link to files on `main`, so they only hold once the first commit is pushed |
| 2026-12-06 | 6 | GitHub Pages site in `docs/` (ported from MeezKit: one page, Tailwind via `npm run build:site`, light/dark screenshots from the mock dev build, social preview, Search Console file), served from `main` `/docs` at `l2techlabs.github.io/l10n-kit`. New app icon (`{A}` + あ, blue) from `apps/desktop/src-tauri/app-icon.png` via `tauri icon`; the site uses the same art | Owner asked for a site and a non-default icon; the icon avoids Google Translate's 文/A look |
| 2026-12-06 | 3 | `useRows` keeps the query per signature instead of a ref updated in an effect | The table's (child) effect called `ensure` first and cached the previous query's rows under the new signature: switching locale could show the old locale's values. Test: `useRows.test.tsx` |
| 2026-12-06 | 2 | Web (i18next) is a new platform sharing `json.rs` (layout, nesting, verbatim hints) with a per-platform string dialect (ICU for JSON, i18next for Web); `JsonOptions` apply to both and the export dialog shows one options group for them | One layout implementation; the two only differ in string syntax and plurals |
| 2026-12-06 | 2 | i18next plurals: `<base>_<form>` keys group into one plural (`arg` `count`) only when `<base>_other` exists, no plain `<base>` key exists, the base is not `…_ordinal`, and every form parses; otherwise the keys stay plain. `=1`/`=2` are dropped with a warning on export | Never lose data: anything not modelled round-trips as plain keys or raw values |
| 2026-12-06 | 2 | i18next `_zero` is mapped per locale: CLDR `zero` where the locale's cardinal categories include it (ar, lv, cy; in Latvian it also covers 10–20, 30, …), otherwise `=0` (i18next v21+ uses `_zero` for count 0 only). Export: `zero` → `_zero` only where the category exists, `=0` → `_zero` only where it does not; the other is a `CannotConvert` warning and never overwrites the real `_zero`. Plural forms are per cell, so one key can hold `=0` in en and `zero` in ar | Coordinator review: `_zero` means different things per locale in i18next |
| 2026-12-06 | 2 | i18next text: a lone `{`/`}` is literal (neutral `{{`/`}}`); a value whose literal brace touches a placeholder or another brace cannot be written (i18next has no escape) and is reported instead | i18next reads `{{` as interpolation whatever comes next |
| 2026-12-06 | 2 | JSON and Web write `<locale>.json` only for the single namespace named `messages`; any other namespace uses `<locale>/<namespace>.json`, even when it is the only one. Previously any single namespace was flattened to `<locale>.json` | A single `en/common.json` now exports back to the same path; i18next's `translation` namespace keeps its folder layout |
| 2026-12-06 | 2 | Spreadsheet is `Platform::Sheet` (`is_app` false): one row per key, one column per locale, one row per plural form, import and export (owner-approved design). Crates `csv` 1.4 (MIT/Unlicense), `calamine` 0.39 (MIT, reads xlsx/xls/ods), `rust_xlsxwriter` 0.105 (MIT/Apache-2.0); XLSX has a fixed creation date so unchanged exports compare equal | Pure Rust, no native deps; stable bytes keep "unchanged" detection working |
| 2026-12-06 | 2 | Sheet import: a missing or empty `namespace` cell means the file stem (`strings.xlsx` is `strings`; a single-namespace project still matches through the only-namespace rule); a key with plural rows ignores its plain row with a warning; plural `arg` is always `count` in the file and the bridge restores the key's existing argument. An empty plural-form cell keeps the project's form (forms are merged, never dropped). Placeholder tables, translate flags and platform scopes are never changed by a sheet; no `files`/`extra` entry is recorded for it | The sheet carries values, not key settings |
| 2026-12-06 | 2 | CSV formula guard: a cell matching `'*[=+\-@\t\r]…` gets one more leading `'` on export and loses one on import, so a value that really starts with `'=` survives | Plain "add `'` before `=`" corrupts values that already start with `'=` |
| 2026-12-06 | 3 | Import takes a file path for Spreadsheet (file picker filtered to csv/xlsx/xls/ods, `pickFile` in `api.ts`), remembered per project with the folders; `read_folder` reads a single file when given one. Export checks for unknown keys only in the files it is about to replace. The CSV/XLSX choice is `sheet_format` in the shared `export_options`, and `export_prefs` now returns the shared JSON options too | Spreadsheets are single files; the old prefs never returned the JSON options |
| 2026-12-06 | 3 | `fixtures/sheet/strings.csv` and `.xlsx` are the exporter's output for the Android fixture (test `sheet_fixtures_match_the_exporter`, regenerate with `L10NKIT_UPDATE_FIXTURES=1`); `fixtures/web` is hand-written i18next (en, pl, ar) | Sheet round trips compare bytes against exporter output |
