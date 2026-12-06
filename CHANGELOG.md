# Changelog

All notable changes to L10nKit are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- First version in development: import, edit, AI-translate and export iOS, Android, Kotlin Multiplatform, Flutter and JSON strings.
- Import templates: the Import dialog can save sample files for each platform, showing the exact format and folder layout L10nKit reads.
- Web (i18next) format: import and export `locales/<lang>/<namespace>.json` (or `<lang>.json`) with `{{name}}` placeholders and suffix plurals (`key_one`, `key_other`, …). Formatted or unescaped interpolation is kept as a raw value, so it round-trips unchanged.
- Spreadsheet (CSV/Excel) format for translators: export every key to `strings.xlsx` or `strings.csv` (one row per key, one column per language, one row per plural form) and import the file they send back. Reads `.csv`, `.xlsx`, `.xls` and `.ods`.
