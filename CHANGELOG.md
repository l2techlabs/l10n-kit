# Changelog

All notable changes to L10nKit are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-12-06

The first release: a free, local-first localization manager for mobile and web teams. No server, no account.

### Added

- **Import and export** iOS String Catalogs (`.xcstrings`), Android `strings.xml`, Compose Multiplatform resources, Flutter `.arb`, JSON (nested or flat, ICU plurals) and Web (i18next) files. Files L10nKit didn't change are written back byte for byte.
- **Spreadsheets for translators:** export every key to `strings.xlsx` or `strings.csv` (one row per key and plural form, one column per language) and import the file they send back. Reads `.csv`, `.xlsx`, `.xls` and `.ods`; empty cells never erase a translation.
- **Import templates:** the Import dialog saves sample files for each format, showing exactly what L10nKit reads.
- **One fast table for every locale:** source and target side by side, an inspector with every translation, placeholders, plurals, description and history; filters for missing, AI draft, outdated, conflict and reviewed; search across 50,000 keys × 30 locales.
- **AI translation with your own key:** OpenAI, OpenRouter, Ollama or any OpenAI-compatible API. Keys stay in the OS keychain. Results arrive as AI drafts for review, checked for placeholders and plural forms.
- **Team sync (experimental):** share a project through Google Drive, OneDrive, Dropbox or Git; concurrent edits are kept and marked as conflicts instead of lost.
- **Signed in-app updates**, SHA-256 checksums, build provenance attestations and VirusTotal scans for every installer.
