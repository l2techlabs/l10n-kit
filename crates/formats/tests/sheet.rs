//! Spreadsheet (CSV/Excel) import and export.

mod common;
use common::*;
use l10nkit_formats::*;
use std::collections::BTreeMap;

fn csv(path: &str, text: &str) -> InFile {
    InFile {
        path: path.into(),
        bytes: text.as_bytes().to_vec(),
    }
}

fn imp(files: &[InFile]) -> ImportResult {
    import(
        Platform::Sheet,
        files,
        &ImportOptions {
            source_locale: Some("en".into()),
        },
    )
    .unwrap()
}

fn exp(cats: &[Catalog], format: SheetFormat) -> ExportResult {
    let mut opts = export_opts(cats, "en", JsonOptions::default());
    opts.sheet = SheetOptions {
        format,
        title: "Demo".into(),
    };
    export(Platform::Sheet, cats, &opts)
}

fn back(r: &ExportResult) -> ImportResult {
    let files: Vec<InFile> = r
        .files
        .iter()
        .map(|f| InFile {
            path: f.path.clone(),
            bytes: f.bytes.clone(),
        })
        .collect();
    imp(&files)
}

fn values(cats: &[Catalog]) -> BTreeMap<(String, String, String), Value> {
    cats.iter()
        .flat_map(|c| {
            c.entries.iter().flat_map(move |e| {
                e.values.iter().map(move |(l, cell)| {
                    (
                        (c.namespace.clone(), e.name.clone(), l.clone()),
                        cell.value.clone(),
                    )
                })
            })
        })
        .collect()
}

fn text(r: &ExportResult) -> String {
    String::from_utf8_lossy(&r.files[0].bytes).into_owned()
}

#[test]
fn headers_are_case_insensitive_and_canonical() {
    let r = imp(&[csv(
        "Strings.csv",
        "Key;EN;pt_BR;Notes;pt-XYZ1;Description\nhome.title;Welcome;Bem-vindo;ignored;?;Home screen title\n",
    )]);
    let cat = &r.catalogs[0];
    // No namespace column: the file stem.
    assert_eq!(cat.namespace, "Strings");
    assert_eq!(cat.locales, ["en", "pt-BR"]);
    assert_eq!(cat.source_locale.as_deref(), Some("en"));
    let e = &cat.entries[0];
    assert_eq!(e.name, "home.title");
    assert_eq!(e.desc.as_deref(), Some("Home screen title"));
    assert_eq!(e.values["pt-BR"].value, Value::text("Bem-vindo"));
    let msgs: Vec<&str> = r.warnings.iter().map(|w| w.message.as_str()).collect();
    assert!(
        msgs.iter().any(|m| m.contains("unknown column `Notes`")),
        "{msgs:?}"
    );
    assert!(
        msgs.iter()
            .any(|m| m.contains("`pt-XYZ1` is not a valid locale code")),
        "{msgs:?}"
    );
    assert!(r.warnings.iter().all(|w| w.kind == WarningKind::Skipped));
}

#[test]
fn key_and_a_locale_column_are_required() {
    for text in ["namespace,en\nx,y\n", "key,description\nk,d\n", ""] {
        let r = imp(&[csv("s.csv", text)]);
        assert!(r.catalogs.is_empty(), "{text:?}");
        assert!(!r.warnings.is_empty(), "{text:?}");
    }
}

#[test]
fn delimiters_bom_and_quoting() {
    let expected = Value::text("Line one\nLine \"two\", with; tab\there");
    for (delim, bom) in [(",", false), (";", true), ("\t", false), (",", true)] {
        let quoted = "\"Line one\nLine \"\"two\"\", with; tab\there\"";
        let body = format!("namespace{delim}key{delim}en\r\napp{delim}k{delim}{quoted}\r\n");
        let text = if bom { format!("\u{feff}{body}") } else { body };
        let r = imp(&[csv("s.csv", &text)]);
        assert!(r.warnings.is_empty(), "{delim:?}: {:?}", r.warnings);
        assert_eq!(r.catalogs[0].namespace, "app");
        assert_eq!(
            r.catalogs[0].entries[0].values["en"].value, expected,
            "{delim:?}"
        );
    }
}

#[test]
fn formula_guard_round_trips() {
    let tricky = ["=SUM(A1:A2)", "+1", "-5 left", "@user", "plain", "\tTab"];
    let mut rows = String::from("key,en\r\n");
    for (i, v) in tricky.iter().enumerate() {
        rows.push_str(&format!("k{i},\"{v}\"\r\n"));
    }
    // A guarded cell from another tool loses its guard.
    rows.push_str("guarded,'=1+1\r\n");
    let mut r = imp(&[csv("s.csv", &rows)]);
    let entries = &mut r.catalogs[0].entries;
    assert_eq!(entries[6].values["en"].value, Value::text("=1+1"));
    // A value that really starts with `'=` survives.
    entries[6].values.get_mut("en").unwrap().value = Value::text("'=quoted");
    let out = exp(&r.catalogs, SheetFormat::Csv);
    let t = text(&out);
    assert!(t.starts_with('\u{feff}'), "BOM");
    assert!(
        t.contains(",'=SUM(A1:A2)") && t.contains(",'-5 left") && t.contains(",''=quoted"),
        "{t}"
    );
    assert!(t.contains("\r\n"), "CRLF");
    let again = back(&out);
    assert_eq!(values(&again.catalogs), values(&r.catalogs));
}

#[test]
fn plural_rows_regroup() {
    let r = imp(&[csv(
        "s.csv",
        "key,plural,description,en,fr\n\
         files,one,Files in a folder,{count} file,{count} fichier\n\
         files,other,,{count} files,{count} fichiers\n\
         files,,,stray,\n\
         files,few,,,\n\
         bad,dozens,,x,\n",
    )]);
    let cat = &r.catalogs[0];
    assert_eq!(cat.entries.len(), 1);
    let e = &cat.entries[0];
    assert_eq!(e.desc.as_deref(), Some("Files in a folder"));
    let Value::Plural { plural, arg } = &e.values["fr"].value else {
        panic!("{:?}", e.values["fr"])
    };
    assert_eq!(arg, "count");
    assert_eq!(plural.len(), 2, "empty cells are no value");
    assert_eq!(plural["other"], "{count} fichiers");
    assert_eq!(e.placeholders[0].name, "count");
    assert_eq!(e.placeholders[0].ty, PlaceholderType::Int);
    let mut keys: Vec<Option<&str>> = r.warnings.iter().map(|w| w.key.as_deref()).collect();
    keys.sort();
    assert_eq!(keys, [Some("bad"), Some("files")], "{:?}", r.warnings);
}

/// Export: source column first, every CLDR form any locale needs, non-translatable keys keep
/// only their source cell, raw values are reported.
#[test]
fn export_layout() {
    let (_, r) = import_fixture(Platform::Android, "android", Some("en"));
    let out = exp(&r.catalogs, SheetFormat::Csv);
    assert_eq!(out.files.len(), 1);
    assert_eq!(out.files[0].path, "strings.csv");
    let t = text(&out);
    let mut lines = t.trim_start_matches('\u{feff}').lines();
    assert_eq!(
        lines.next(),
        Some("namespace,key,plural,description,en,ar,fr,pt-BR,zh-Hans")
    );
    let rows: Vec<&str> = t.lines().filter(|l| l.contains(",files_count,")).collect();
    let forms: Vec<&str> = rows.iter().map(|l| l.split(',').nth(2).unwrap()).collect();
    assert_eq!(forms, ["zero", "one", "two", "few", "many", "other"]);
    let app_name = t.lines().find(|l| l.contains(",app_name,")).unwrap();
    assert!(app_name.ends_with(",,,,"), "{app_name}");
    assert!(
        out.warnings
            .iter()
            .any(|w| w.kind == WarningKind::RawValue && w.key.as_deref() == Some("planets"))
    );
    // Everything but the raw values comes back.
    let again = back(&out);
    let mut want = values(&r.catalogs);
    want.retain(|(_, k, l), v| !matches!(v, Value::Raw { .. }) && (k != "app_name" || l == "en"));
    assert_eq!(values(&again.catalogs), want);
}

#[test]
fn xlsx_round_trip() {
    let (_, r) = import_fixture(Platform::Web, "web", Some("en"));
    let out = exp(&r.catalogs, SheetFormat::Xlsx);
    assert_eq!(out.files[0].path, "strings.xlsx");
    assert_eq!(
        out.files[0].bytes,
        exp(&r.catalogs, SheetFormat::Xlsx).files[0].bytes,
        "stable bytes"
    );
    let again = back(&out);
    assert!(again.warnings.is_empty(), "{:?}", again.warnings);
    let mut want = values(&r.catalogs);
    want.retain(|_, v| !matches!(v, Value::Raw { .. }));
    assert_eq!(values(&again.catalogs), want);
    // CSV says the same.
    assert_eq!(
        values(&back(&exp(&r.catalogs, SheetFormat::Csv)).catalogs),
        want
    );
}

#[test]
fn not_a_workbook() {
    let r = imp(&[InFile {
        path: "strings.xlsx".into(),
        bytes: b"not a zip".to_vec(),
    }]);
    assert!(r.catalogs.is_empty());
    assert_eq!(r.warnings[0].kind, WarningKind::Parse);
    let r = imp(&[InFile {
        path: "strings.csv".into(),
        bytes: b"key,en\nk,\xff\xfe\n".to_vec(),
    }]);
    assert!(r.warnings[0].message.contains("UTF-8"));
}
