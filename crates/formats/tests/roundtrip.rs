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

#[test]
fn web_i18next_fixture() {
    let r = roundtrip(Platform::Web, "web", "en", JsonOptions::default());
    assert_eq!(r.catalogs.len(), 1);
    let cat = &r.catalogs[0];
    assert_eq!(cat.namespace, "translation");
    assert_eq!(cat.locales, ["ar", "en", "pl"]);
    let e = |n: &str| cat.entries.iter().find(|e| e.name == n).unwrap();
    assert_eq!(
        e("app.greeting").values["en"].value,
        Value::text("Hello, {userName}!")
    );
    // `{{ userName }}` is the same placeholder; the spacing comes back from the verbatim hint.
    assert_eq!(
        e("app.welcome").values["en"].value,
        Value::text("Hi {userName}, welcome back")
    );
    assert_eq!(
        e("braces").values["en"].value,
        Value::text("Use {{curly}} braces")
    );
    assert_eq!(
        e("nesting").values["en"].value,
        Value::text("$t(app.title) is ready")
    );
    let Value::Plural { plural, arg } = &e("cart.items").values["pl"].value else {
        panic!("cart.items is not a plural")
    };
    assert_eq!(arg, "count");
    assert_eq!(
        plural.keys().map(String::as_str).collect::<Vec<_>>(),
        ["few", "many", "one", "other"]
    );
    assert_eq!(plural["few"], "{count} produkty");
    assert!(
        matches!(&e("cart.items").values["ar"].value, Value::Plural { plural, .. } if plural.len() == 6)
    );
    // `_zero` is CLDR `zero` in Arabic, but only "exactly 0" in English: both survive in one key.
    let forms = |loc: &str| match &e("cart.items").values[loc].value {
        Value::Plural { plural, .. } => plural.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(forms("ar")["zero"], "لا عناصر");
    assert!(!forms("ar").contains_key("=0"));
    assert_eq!(forms("en")["=0"], "Your cart has no items");
    assert!(!forms("en").contains_key("zero"));
    // The plural sits where its first form was.
    let pos = |n: &str| cat.entries.iter().position(|e| e.name == n).unwrap();
    assert!(pos("app.welcome") < pos("cart.items") && pos("cart.items") < pos("cart.total"));
    let unread = e("inbox.unread");
    assert_eq!(
        unread
            .placeholders
            .iter()
            .map(|p| (p.name.as_str(), p.ty))
            .collect::<Vec<_>>(),
        [
            ("count", PlaceholderType::Int),
            ("sender", PlaceholderType::String)
        ]
    );
    // Ordinal plurals stay plain keys.
    assert_eq!(
        e("place_ordinal_two").values["en"].value,
        Value::text("{count}nd place")
    );
    assert!(cat.entries.iter().all(|e| e.name != "place_ordinal"));
    for raw in ["cart.total", "html", "flags"] {
        assert!(
            matches!(&e(raw).values["en"].value, Value::Raw { raw } if raw.format == "web"),
            "{raw}"
        );
    }
    assert!(
        r.warnings
            .iter()
            .any(|w| w.kind == WarningKind::RawValue && w.key.as_deref() == Some("cart.total"))
    );
}

/// JSON's ICU plurals become i18next suffix keys; a plural selected by another argument is
/// rewritten to `count` with a warning; a plain key named like a plural form is a collision.
#[test]
fn web_export_rules() {
    let (_, r) = import_fixture(Platform::Json, "json/nested", Some("en"));
    let out = export(
        Platform::Web,
        &r.catalogs,
        &export_opts(&r.catalogs, "en", JsonOptions::default()),
    );
    let en = out
        .files
        .iter()
        .find(|f| f.path == "en/common.json")
        .unwrap();
    let text = String::from_utf8_lossy(&en.bytes);
    assert!(text.contains("\"items_one\": \"{{count}} item\""), "{text}");
    assert!(text.contains("\"items_zero\": \"No items\""), "{text}");
    assert!(
        text.contains("\"greeting\": \"Hello, {{userName}}!\""),
        "{text}"
    );

    let cell = |v: Value| Cell {
        value: v,
        needs_review: false,
        extra: None,
    };
    let entry = |name: &str, v: Value| Entry {
        name: name.into(),
        desc: None,
        placeholders: vec![],
        translate: true,
        extra: None,
        values: [("en".to_string(), cell(v))].into(),
        names: Default::default(),
    };
    let plural = |arg: &str| Value::Plural {
        plural: [
            ("one".to_string(), format!("{{{arg}}} file")),
            ("other".to_string(), format!("{{{arg}}} files")),
        ]
        .into(),
        arg: arg.into(),
    };
    let cat = Catalog {
        namespace: JSON_DEFAULT_NAMESPACE.into(),
        source_locale: Some("en".into()),
        locales: vec!["en".into()],
        entries: vec![
            entry("files", plural("n")),
            entry("dogs", plural("count")),
            entry("dogs_one", Value::text("clash")),
            entry("lit", Value::text("{{{x}")),
        ],
        extra: None,
    };
    let cats = [cat];
    let out = export(
        Platform::Web,
        &cats,
        &export_opts(&cats, "en", JsonOptions::default()),
    );
    let text = String::from_utf8_lossy(&out.files[0].bytes).into_owned();
    assert_eq!(out.files[0].path, "en.json");
    assert!(
        text.contains("\"files_other\": \"{{count}} files\""),
        "{text}"
    );
    let kinds = |key: &str| {
        out.warnings
            .iter()
            .filter(|w| w.key.as_deref() == Some(key))
            .map(|w| w.kind)
            .collect::<Vec<_>>()
    };
    assert_eq!(kinds("files"), [WarningKind::CannotConvert]);
    assert_eq!(kinds("dogs"), [WarningKind::NameCollision]);
    assert_eq!(kinds("dogs_one"), [WarningKind::NameCollision]);
    assert_eq!(kinds("lit"), [WarningKind::CannotConvert]);
    assert!(!text.contains("dogs"), "{text}");
}

/// i18next's `_zero` per locale: the CLDR `zero` category where the locale has one (ar, lv),
/// otherwise the exact `=0` selector (en). What cannot be said is reported, never overwritten.
#[test]
fn web_zero_follows_the_locale() {
    let file = |path: &str, text: &str| InFile {
        path: path.into(),
        bytes: text.as_bytes().to_vec(),
    };
    let r = import(
        Platform::Web,
        &[
            file(
                "en.json",
                r#"{"k_zero":"none","k_one":"one","k_other":"many"}"#,
            ),
            file(
                "lv.json",
                r#"{"k_zero":"nulle","k_one":"viens","k_other":"daudz"}"#,
            ),
        ],
        &ImportOptions {
            source_locale: Some("en".into()),
        },
    )
    .unwrap();
    let e = &r.catalogs[0].entries[0];
    let forms = |loc: &str| match &e.values[loc].value {
        Value::Plural { plural, .. } => plural.keys().cloned().collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(forms("en"), ["=0", "one", "other"]);
    assert_eq!(forms("lv"), ["one", "other", "zero"]);

    // Export: a plural with both `=0` and `zero` in each locale.
    let both = Value::Plural {
        plural: [
            ("=0", "exactly none"),
            ("zero", "cldr zero"),
            ("one", "{count} x"),
            ("other", "{count} xs"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect(),
        arg: "count".into(),
    };
    let cell = || Cell {
        value: both.clone(),
        needs_review: false,
        extra: None,
    };
    let cat = Catalog {
        namespace: JSON_DEFAULT_NAMESPACE.into(),
        source_locale: Some("en".into()),
        locales: vec!["ar".into(), "en".into()],
        entries: vec![Entry {
            name: "k".into(),
            desc: None,
            placeholders: vec![],
            translate: true,
            extra: None,
            values: [("en".to_string(), cell()), ("ar".to_string(), cell())].into(),
            names: Default::default(),
        }],
        extra: None,
    };
    let cats = [cat];
    let out = export(
        Platform::Web,
        &cats,
        &export_opts(&cats, "en", JsonOptions::default()),
    );
    let text = |path: &str| {
        let f = out.files.iter().find(|f| f.path == path).unwrap();
        String::from_utf8_lossy(&f.bytes).into_owned()
    };
    assert!(text("en.json").contains("\"k_zero\": \"exactly none\""));
    assert!(text("ar.json").contains("\"k_zero\": \"cldr zero\""));
    let warned = |loc: &str, form: &str| {
        out.warnings.iter().any(|w| {
            w.kind == WarningKind::CannotConvert
                && w.locale.as_deref() == Some(loc)
                && w.message.contains(&format!("`{form}`"))
        })
    };
    assert!(warned("en", "zero"), "{:?}", out.warnings);
    assert!(warned("ar", "=0"), "{:?}", out.warnings);
    assert_eq!(out.warnings.len(), 2, "{:?}", out.warnings);
}
