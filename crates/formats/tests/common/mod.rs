#![allow(dead_code)]

use l10nkit_formats::*;
use std::path::{Path, PathBuf};

pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// Every file under `fixtures/<dir>`, with paths relative to it.
pub fn load(dir: &str) -> Vec<InFile> {
    fn walk(root: &Path, p: &Path, out: &mut Vec<InFile>) {
        let mut entries: Vec<_> = std::fs::read_dir(p)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for e in entries {
            if e.is_dir() {
                walk(root, &e, out);
            } else {
                let rel = e
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push(InFile {
                    path: rel,
                    bytes: std::fs::read(&e).unwrap(),
                });
            }
        }
    }
    let root = fixtures().join(dir);
    let mut out = Vec::new();
    walk(&root, &root, &mut out);
    out
}

pub fn import_fixture(
    platform: Platform,
    dir: &str,
    source: Option<&str>,
) -> (Vec<InFile>, ImportResult) {
    let files = load(dir);
    let r = import(
        platform,
        &files,
        &ImportOptions {
            source_locale: source.map(str::to_string),
        },
    )
    .unwrap();
    (files, r)
}

pub fn export_opts(cats: &[Catalog], source: &str, json: JsonOptions) -> ExportOptions {
    let mut locales: Vec<String> = cats.iter().flat_map(|c| c.locales.clone()).collect();
    locales.sort();
    locales.dedup();
    ExportOptions {
        source_locale: source.to_string(),
        locales,
        json,
        sheet: SheetOptions::default(),
    }
}
