//! Cross-platform conversion: placeholder tables, plurals, and warnings for what cannot convert.

mod common;
use common::*;
use l10nkit_formats::*;

fn file(path: &str, text: &str) -> InFile {
    InFile {
        path: path.into(),
        bytes: text.as_bytes().to_vec(),
    }
}

fn imp(platform: Platform, files: Vec<InFile>) -> Vec<Catalog> {
    let r = import(
        platform,
        &files,
        &ImportOptions {
            source_locale: Some("en".into()),
        },
    )
    .unwrap();
    assert!(
        r.warnings.iter().all(|w| w.kind != WarningKind::Parse),
        "{:?}",
        r.warnings
    );
    r.catalogs
}

fn exp(platform: Platform, cats: &[Catalog]) -> ExportResult {
    let mut opts = export_opts(
        cats,
        "en",
        JsonOptions {
            nested: false,
            indent: 2,
        },
    );
    opts.sheet.format = SheetFormat::Csv;
    export(platform, cats, &opts)
}

/// A CSV cell, quoted.
fn csv_cell(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

fn text(r: &ExportResult) -> String {
    r.files
        .iter()
        .map(|f| String::from_utf8_lossy(&f.bytes).into_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

/// One English string in each format, with the given value as written by that format.
fn single(platform: Platform, value: &str) -> Vec<InFile> {
    match platform {
        Platform::Ios => vec![file(
            "Localizable.xcstrings",
            &format!(
                r#"{{"sourceLanguage":"en","strings":{{"k":{{"localizations":{{"en":{{"stringUnit":{{"state":"translated","value":{}}}}}}}}}}},"version":"1.0"}}"#,
                serde_json::to_string(value).unwrap()
            ),
        )],
        Platform::Android | Platform::Kmp => vec![file(
            "values/strings.xml",
            &format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n    <string name=\"k\">{value}</string>\n</resources>\n"
            ),
        )],
        Platform::Flutter => vec![file(
            "app_en.arb",
            &format!(
                "{{\n  \"@@locale\": \"en\",\n  \"k\": {}\n}}\n",
                serde_json::to_string(value).unwrap()
            ),
        )],
        Platform::Json | Platform::Web => vec![file(
            if platform == Platform::Json {
                "en.json"
            } else {
                "en/translation.json"
            },
            &format!(
                "{{\n  \"k\": {}\n}}\n",
                serde_json::to_string(value).unwrap()
            ),
        )],
        Platform::Sheet => vec![file(
            "strings.csv",
            &format!("key,en\r\nk,{}\r\n", csv_cell(value)),
        )],
    }
}

/// The value of key `k` as written by `platform`.
fn written(platform: Platform, cats: &[Catalog]) -> String {
    let r = exp(platform, cats);
    assert!(r.warnings.is_empty(), "{platform:?}: {:?}", r.warnings);
    let back = imp(
        platform,
        r.files
            .iter()
            .map(|f| file(&f.path, &String::from_utf8_lossy(&f.bytes)))
            .collect(),
    );
    // Read the raw string back out of the written file.
    let t = text(&r);
    match platform {
        Platform::Ios => {
            let v: serde_json::Value = serde_json::from_str(&t).unwrap();
            v["strings"]["k"]["localizations"]["en"]["stringUnit"]["value"]
                .as_str()
                .unwrap()
                .to_string()
        }
        Platform::Android | Platform::Kmp => {
            let s = t.split("<string name=\"k\">").nth(1).unwrap();
            assert!(!back.is_empty());
            s.split("</string>").next().unwrap().to_string()
        }
        Platform::Flutter | Platform::Json | Platform::Web => {
            let v: serde_json::Value = serde_json::from_str(&t).unwrap();
            v["k"].as_str().unwrap().to_string()
        }
        // Cells hold the neutral text as is.
        Platform::Sheet => match &back[0].entries[0].values["en"].value {
            Value::Text(s) => s.clone(),
            other => panic!("{other:?}"),
        },
    }
}

#[test]
fn placeholder_table() {
    use Platform::*;
    // (from, written there) → expected in [ios, android, kmp, flutter, json]; web and sheet
    // follow from json (web doubles the braces, the sheet holds the neutral text).
    let rows: &[(Platform, &str, [&str; 5])] = &[
        (
            Ios,
            "Hi %@",
            ["Hi %@", "Hi %s", "Hi %1$s", "Hi {arg1}", "Hi {arg1}"],
        ),
        (
            Ios,
            "%lld left",
            [
                "%lld left",
                "%d left",
                "%1$d left",
                "{arg1} left",
                "{arg1} left",
            ],
        ),
        (
            Ios,
            "Price %.2f",
            [
                "Price %.2f",
                "Price %.2f",
                "Price %1$s",
                "Price {arg1}",
                "Price {arg1}",
            ],
        ),
        (
            Ios,
            "%1$@ and %2$@",
            [
                "%1$@ and %2$@",
                "%1$s and %2$s",
                "%1$s and %2$s",
                "{arg1} and {arg2}",
                "{arg1} and {arg2}",
            ],
        ),
        (
            Android,
            "Hi %1$s",
            ["Hi %@", "Hi %1$s", "Hi %1$s", "Hi {arg1}", "Hi {arg1}"],
        ),
        (
            Android,
            "%d left",
            [
                "%lld left",
                "%d left",
                "%1$d left",
                "{arg1} left",
                "{arg1} left",
            ],
        ),
        (
            Android,
            "Price %.2f",
            [
                "Price %.2f",
                "Price %.2f",
                "Price %1$s",
                "Price {arg1}",
                "Price {arg1}",
            ],
        ),
        (
            Kmp,
            "%1$s has %2$d",
            [
                "%1$@ has %2$lld",
                "%1$s has %2$d",
                "%1$s has %2$d",
                "{arg1} has {arg2}",
                "{arg1} has {arg2}",
            ],
        ),
        (
            Flutter,
            "Hi {name}",
            ["Hi %@", "Hi %s", "Hi %1$s", "Hi {name}", "Hi {name}"],
        ),
        (
            Json,
            "{a} and {b}",
            [
                "%1$@ and %2$@",
                "%1$s and %2$s",
                "%1$s and %2$s",
                "{a} and {b}",
                "{a} and {b}",
            ],
        ),
        (
            Json,
            "100% {x}",
            ["100%% %@", "100%% %s", "100% %1$s", "100% {x}", "100% {x}"],
        ),
        (
            Web,
            "{{a}} and {{b}}",
            [
                "%1$@ and %2$@",
                "%1$s and %2$s",
                "%1$s and %2$s",
                "{a} and {b}",
                "{a} and {b}",
            ],
        ),
        (
            Sheet,
            "Hi {name}, 50%",
            [
                "Hi %@, 50%%",
                "Hi %s, 50%%",
                "Hi %1$s, 50%",
                "Hi {name}, 50%",
                "Hi {name}, 50%",
            ],
        ),
    ];
    for (from, value, expected) in rows {
        let cats = imp(*from, single(*from, value));
        let web = expected[4].replace('{', "{{").replace('}', "}}");
        let mut expected = expected.to_vec();
        expected.extend([web.as_str(), expected[4]]);
        for (to, want) in Platform::ALL.iter().zip(&expected) {
            assert_eq!(&written(*to, &cats), want, "{from:?} `{value}` → {to:?}");
            // And back: importing what we wrote gives the same neutral value.
            let r = exp(*to, &cats);
            let back = imp(
                *to,
                r.files
                    .iter()
                    .map(|f| file(&f.path, &String::from_utf8_lossy(&f.bytes)))
                    .collect(),
            );
            assert_eq!(
                back[0].entries[0].values["en"].value,
                cats[0].entries[0].values["en"]
                    .value
                    .clone()
                    .renamed(&cats[0], &back[0]),
                "{from:?} `{value}` → {to:?} → back"
            );
        }
    }
}

/// Neutral names differ by origin (`arg1` vs `name`); compare by position instead.
trait Renamed {
    fn renamed(self, from: &Catalog, to: &Catalog) -> Value;
}
impl Renamed for Value {
    fn renamed(self, from: &Catalog, to: &Catalog) -> Value {
        let (a, b) = (&from.entries[0].placeholders, &to.entries[0].placeholders);
        let mut s = match self {
            Value::Text(s) => s,
            other => return other,
        };
        let pairs: Vec<(String, String)> = a
            .iter()
            .zip(b)
            .map(|(x, y)| (format!("{{{}}}", x.name), format!("{{\u{0}{}}}", y.name)))
            .collect();
        for (x, y) in &pairs {
            s = s.replace(x, y);
        }
        Value::Text(s.replace('\u{0}', ""))
    }
}

#[test]
fn reordered_translation() {
    let files = vec![
        file(
            "values/strings.xml",
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n    <string name=\"k\">%1$s shared %2$s</string>\n</resources>\n",
        ),
        file(
            "values-fr/strings.xml",
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n    <string name=\"k\">%2$s partagé par %1$s</string>\n</resources>\n",
        ),
    ];
    let cats = imp(Platform::Android, files);
    let ios = text(&exp(Platform::Ios, &cats));
    assert!(ios.contains("\"%2$@ partagé par %1$@\""), "{ios}");
    let arb = text(&exp(Platform::Flutter, &cats));
    assert!(arb.contains("\"{arg2} partagé par {arg1}\""), "{arb}");
}

fn plural_files(platform: Platform) -> Vec<InFile> {
    match platform {
        Platform::Ios => vec![file(
            "L.xcstrings",
            r#"{"sourceLanguage":"en","strings":{"k":{"localizations":{"en":{"variations":{"plural":{"one":{"stringUnit":{"state":"translated","value":"%lld file"}},"other":{"stringUnit":{"state":"translated","value":"%lld files"}}}}}}}},"version":"1.0"}"#,
        )],
        Platform::Android => vec![file(
            "values/strings.xml",
            "<resources><plurals name=\"k\"><item quantity=\"one\">%d file</item><item quantity=\"other\">%d files</item></plurals></resources>",
        )],
        Platform::Kmp => vec![file(
            "values/strings.xml",
            "<resources><plurals name=\"k\"><item quantity=\"one\">%1$d file</item><item quantity=\"other\">%1$d files</item></plurals></resources>",
        )],
        Platform::Flutter => vec![file(
            "app_en.arb",
            r#"{"@@locale":"en","k":"{count, plural, one{{count} file} other{{count} files}}"}"#,
        )],
        Platform::Json => vec![file(
            "en.json",
            r#"{"k":"{count, plural, one{# file} other{# files}}"}"#,
        )],
        Platform::Web => vec![file(
            "en.json",
            r#"{"k_one":"{{count}} file","k_other":"{{count}} files"}"#,
        )],
        Platform::Sheet => vec![file(
            "strings.csv",
            "key,plural,en\nk,one,{count} file\nk,other,{count} files\n",
        )],
    }
}

#[test]
fn plurals_convert_across_all_formats() {
    for from in Platform::ALL {
        let cats = imp(from, plural_files(from));
        let v = &cats[0].entries[0].values["en"].value;
        let Value::Plural { plural, arg } = v else {
            panic!("{from:?}: {v:?}")
        };
        assert_eq!(arg, "count", "{from:?}");
        assert_eq!(plural["other"], "{count} files", "{from:?}");
        for to in Platform::ALL {
            let r = exp(to, &cats);
            assert!(r.warnings.is_empty(), "{from:?} → {to:?}: {:?}", r.warnings);
            let back = imp(
                to,
                r.files
                    .iter()
                    .map(|f| file(&f.path, &String::from_utf8_lossy(&f.bytes)))
                    .collect(),
            );
            assert_eq!(
                &back[0].entries[0].values["en"].value, v,
                "{from:?} → {to:?}"
            );
        }
    }
}

#[test]
fn exact_selectors_are_reported() {
    let cats = imp(
        Platform::Flutter,
        vec![file(
            "app_en.arb",
            r#"{"@@locale":"en","k":"{n, plural, =0{none} =1{one} other{{n} items}}"}"#,
        )],
    );
    for to in [
        Platform::Android,
        Platform::Kmp,
        Platform::Ios,
        Platform::Web,
    ] {
        let r = exp(to, &cats);
        assert!(
            r.warnings
                .iter()
                .any(|w| w.kind == WarningKind::CannotConvert && w.key.as_deref() == Some("k")),
            "{to:?}: {:?}",
            r.warnings
        );
    }
    let ios = text(&exp(Platform::Ios, &cats));
    assert!(ios.contains("\"zero\""), "=0 maps to zero on iOS: {ios}");
}

fn raw_format(p: Platform) -> &'static str {
    match p {
        Platform::Ios => "xcstrings",
        Platform::Flutter => "arb",
        other => other.as_str(),
    }
}

#[test]
fn projects_export_to_every_other_platform() {
    let sets = [
        (Platform::Ios, "ios"),
        (Platform::Android, "android"),
        (Platform::Kmp, "kmp"),
        (Platform::Flutter, "flutter"),
        (Platform::Json, "json/nested"),
        (Platform::Json, "json/flat"),
        (Platform::Web, "web"),
        (Platform::Sheet, "sheet"),
    ];
    for (from, dir) in sets {
        let (_, r) = import_fixture(from, dir, Some("en"));
        for to in Platform::ALL {
            let opts = export_opts(&r.catalogs, "en", JsonOptions::default());
            let out = export(to, &r.catalogs, &opts);
            assert!(!out.files.is_empty(), "{dir} → {to:?}: no files");
            for cat in &r.catalogs {
                for e in &cat.entries {
                    for (loc, cell) in &e.values {
                        let reported = out.warnings.iter().any(|w| {
                            w.key.as_deref() == Some(&e.name)
                                && (w.locale.is_none() || w.locale.as_deref() == Some(loc))
                        });
                        if let Value::Raw { raw } = &cell.value
                            && raw.format != raw_format(to)
                        {
                            assert!(
                                reported,
                                "{dir} → {to:?}: raw {}/{loc} not reported",
                                e.name
                            );
                        }
                    }
                }
            }
            // What we wrote parses again.
            let back: Vec<InFile> = out
                .files
                .iter()
                .map(|f| InFile {
                    path: f.path.clone(),
                    bytes: f.bytes.clone(),
                })
                .collect();
            let again = import(
                to,
                &back,
                &ImportOptions {
                    source_locale: Some("en".into()),
                },
            )
            .unwrap();
            assert!(
                again.warnings.iter().all(|w| w.kind != WarningKind::Parse),
                "{dir} → {to:?}: {:?}",
                again.warnings
            );
            // A sheet row may list a key without any value; there is nothing to write for it.
            let n_in: usize = r
                .catalogs
                .iter()
                .map(|c| c.entries.iter().filter(|e| !e.values.is_empty()).count())
                .sum();
            let n_back: usize = again.catalogs.iter().map(|c| c.entries.len()).sum();
            let skipped = out
                .warnings
                .iter()
                .filter(|w| w.key.is_some())
                .map(|w| (&w.namespace, w.key.clone()))
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            assert!(
                n_back + skipped >= n_in,
                "{dir} → {to:?}: {n_back} keys back + {skipped} reported < {n_in}"
            );
        }
    }
}
