//! Import then export to the same platform reproduces every fixture byte for byte.

mod common;
use common::*;
use l10nkit_formats::*;

fn roundtrip(platform: Platform, dir: &str, source: &str, json: JsonOptions) -> ImportResult {
    let (files, r) = import_fixture(platform, dir, Some(source));
    assert!(
        !r.catalogs.is_empty(),
        "{dir}: nothing imported; warnings: {:#?}",
        r.warnings
    );
    assert!(
        !r.warnings.iter().any(|w| w.kind == WarningKind::Parse),
        "{dir}: parse warnings {:#?}",
        r.warnings
    );
    let out = export(
        platform,
        &r.catalogs,
        &export_opts(&r.catalogs, source, json),
    );
    let inputs: Vec<&InFile> = files
        .iter()
        .filter(|f| is_candidate(platform, &f.path))
        .collect();
    assert_eq!(
        out.files.len(),
        inputs.len(),
        "{dir}: file count; got {:?}",
        out.files.iter().map(|f| &f.path).collect::<Vec<_>>()
    );
    for o in &out.files {
        let input = inputs
            .iter()
            .find(|f| f.path == o.path || f.path.ends_with(&format!("/{}", o.path)))
            .unwrap_or_else(|| panic!("{dir}: unexpected output file {}", o.path));
        let (a, b) = (
            String::from_utf8_lossy(&input.bytes),
            String::from_utf8_lossy(&o.bytes),
        );
        if a != b {
            for (i, (x, y)) in a.lines().zip(b.lines()).enumerate() {
                if x != y {
                    panic!(
                        "{dir}/{}: first difference at line {}:\n  in:  {x}\n  out: {y}",
                        o.path,
                        i + 1
                    );
                }
            }
            panic!(
                "{dir}/{}: differs in length or trailing newline\n--- out ---\n{b}",
                o.path
            );
        }
    }
    r
}

#[test]
fn ios_xcode_fixture() {
    let r = roundtrip(Platform::Ios, "ios", "en", JsonOptions::default());
    let cat = &r.catalogs[0];
    assert_eq!(cat.namespace, "Localizable");
    assert_eq!(cat.locales, ["ar", "en", "fr", "pt-BR", "zh-Hans"]);
    let files = cat.entries.iter().find(|e| e.name == "%lld files").unwrap();
    assert_eq!(files.desc.as_deref(), Some("Number of files in a folder"));
    assert!(
        matches!(&files.values["en"].value, Value::Plural { arg, plural } if arg == "count" && plural["other"] == "{count} files")
    );
    assert!(files.values["pt-BR"].needs_review);
    assert_eq!(files.placeholders[0].spec[&Platform::Ios], "%lld");
    let share = cat
        .entries
        .iter()
        .find(|e| e.name == "share_message")
        .unwrap();
    assert_eq!(
        share.values["fr"].value,
        Value::text("{arg2} partagé par {arg1}")
    );
    let brand = cat.entries.iter().find(|e| e.name == "Brand Name").unwrap();
    assert!(!brand.translate);
    assert_eq!(brand.values["en"].value, Value::text("Brand Name"));
    let welcome = cat.entries.iter().find(|e| e.name == "Welcome").unwrap();
    assert_eq!(welcome.values["ar"].value, Value::text("مرحبًا"));
    let device = cat
        .entries
        .iter()
        .find(|e| e.name == "tap_to_continue")
        .unwrap();
    assert!(matches!(&device.values["en"].value, Value::Raw { .. }));
    assert!(r.warnings.iter().any(|w| w.kind == WarningKind::RawValue && w.key.as_deref() == Some("photos_in_album")));
    let progress = cat.entries.iter().find(|e| e.name == "progress").unwrap();
    assert_eq!(progress.values["en"].value, Value::text("{arg1}% complete"));
}

#[test]
fn android_fixture() {
    let r = roundtrip(Platform::Android, "android", "en", JsonOptions::default());
    let cat = &r.catalogs[0];
    assert_eq!(cat.namespace, "strings");
    assert_eq!(cat.locales, ["ar", "en", "fr", "pt-BR", "zh-Hans"]);
    let e = |n: &str| cat.entries.iter().find(|e| e.name == n).unwrap();
    assert!(!e("app_name").translate);
    assert_eq!(
        e("greeting").desc.as_deref(),
        Some("Greeting on the home screen")
    );
    assert_eq!(
        e("files_count").desc.as_deref(),
        Some("Number of files in a folder")
    );
    assert_eq!(
        e("quote").values["en"].value,
        Value::text("Don't say \"never\"")
    );
    assert_eq!(e("handle").values["en"].value, Value::text("@username"));
    assert_eq!(
        e("terms").values["en"].value,
        Value::text("Terms & Conditions <v2>")
    );
    assert_eq!(
        e("cdata").values["en"].value,
        Value::text("<b>Bold</b> text")
    );
    assert_eq!(e("padded").values["en"].value, Value::text("  padded  "));
    assert_eq!(
        e("braces").values["en"].value,
        Value::text("Use {{curly}} braces")
    );
    assert_eq!(
        e("progress").values["en"].value,
        Value::text("{arg1}% complete")
    );
    assert_eq!(
        e("discount").values["en"].value,
        Value::text("Save 50% today")
    );
    assert_eq!(e("price_label").placeholders[0].ty, PlaceholderType::Float);
    assert_eq!(
        e("share_message").values["fr"].value,
        Value::text("{arg2} partagé par {arg1}")
    );
    assert!(matches!(
        &e("planets").values["en"].value,
        Value::Raw { .. }
    ));
    assert!(
        matches!(&e("files_count").values["ar"].value, Value::Plural { plural, .. } if plural.len() == 6)
    );
}

#[test]
fn kmp_fixture() {
    let r = roundtrip(Platform::Kmp, "kmp", "en", JsonOptions::default());
    let cat = &r.catalogs[0];
    assert_eq!(cat.locales, ["ar", "en", "fr", "pt-BR", "zh", "zh-Hans"]);
    let e = |n: &str| cat.entries.iter().find(|e| e.name == n).unwrap();
    assert_eq!(
        e("quote").values["en"].value,
        Value::text("Don't say \"never\" @home?")
    );
    assert_eq!(
        e("multiline").values["en"].value,
        Value::text("First line\nSecond line\twith tab ★")
    );
    assert_eq!(
        e("progress").values["en"].value,
        Value::text("100% complete")
    );
    assert_eq!(e("new_messages").placeholders[0].ty, PlaceholderType::Int);
    assert!(
        matches!(&e("files_count").values["en"].value, Value::Plural { arg, .. } if arg == "count")
    );
}

#[test]
fn flutter_fixture() {
    let r = roundtrip(Platform::Flutter, "flutter", "en", JsonOptions::default());
    let cat = &r.catalogs[0];
    assert_eq!(cat.namespace, "app");
    assert_eq!(cat.locales, ["ar", "en", "fr", "pt-BR", "zh-Hans"]);
    let e = |n: &str| cat.entries.iter().find(|e| e.name == n).unwrap();
    assert_eq!(e("greeting").placeholders[0].name, "userName");
    assert_eq!(
        e("greeting").desc.as_deref(),
        Some("Greeting on the home screen")
    );
    assert!(
        matches!(&e("itemCount").values["en"].value, Value::Plural { plural, .. } if plural["=0"] == "No items")
    );
    assert!(matches!(
        &e("pronoun").values["en"].value,
        Value::Raw { .. }
    ));
    assert!(matches!(
        &e("cartSummary").values["en"].value,
        Value::Raw { .. }
    ));
    assert_eq!(e("priceLabel").placeholders[0].ty, PlaceholderType::Float);
}

#[test]
fn json_nested_fixture() {
    let r = roundtrip(
        Platform::Json,
        "json/nested",
        "en",
        JsonOptions {
            nested: true,
            indent: 2,
        },
    );
    assert_eq!(
        r.catalogs
            .iter()
            .map(|c| c.namespace.as_str())
            .collect::<Vec<_>>(),
        ["common", "settings"]
    );
    let common = &r.catalogs[0];
    let e = |n: &str| common.entries.iter().find(|e| e.name == n).unwrap();
    assert!(matches!(
        &e("cart.items").values["en"].value,
        Value::Plural { .. }
    ));
    assert_eq!(
        e("braces").values["en"].value,
        Value::text("Use {{curly}} braces")
    );
    assert!(matches!(&e("limits").values["en"].value, Value::Raw { .. }));
    assert!(matches!(
        &e("cart.summary").values["en"].value,
        Value::Raw { .. }
    ));
}

#[test]
fn json_flat_fixture() {
    let r = roundtrip(
        Platform::Json,
        "json/flat",
        "en",
        JsonOptions {
            nested: false,
            indent: 4,
        },
    );
    assert_eq!(r.catalogs[0].namespace, JSON_DEFAULT_NAMESPACE);
    assert_eq!(r.catalogs[0].entries[0].name, "app.title");
}
