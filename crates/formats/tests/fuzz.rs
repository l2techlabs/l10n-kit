//! `import` never panics on arbitrary bytes (PROPTEST_CASES overrides the local default of 256).

use l10nkit_formats::*;
use proptest::prelude::*;

fn config() -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(256);
    ProptestConfig {
        cases,
        ..ProptestConfig::default()
    }
}

/// Mostly-structured noise: fragments of each syntax glued together, plus raw bytes.
fn noisy() -> impl Strategy<Value = Vec<u8>> {
    let piece = prop_oneof![
        Just("<?xml version=\"1.0\"?>".to_string()),
        Just("<resources>".to_string()),
        Just("</resources>".to_string()),
        Just("<string name=\"a\">".to_string()),
        Just("</string>".to_string()),
        Just("<plurals name=\"p\"><item quantity=\"one\">".to_string()),
        Just("</item></plurals>".to_string()),
        Just("<![CDATA[".to_string()),
        Just("]]>".to_string()),
        Just("<!--".to_string()),
        Just("&amp;&#x1F600;&bogus;".to_string()),
        Just("\\u12".to_string()),
        Just("%1$s %lld %% %.2f %".to_string()),
        Just(
            "{\"sourceLanguage\":\"en\",\"strings\":{\"k\":{\"localizations\":{\"en\":".to_string()
        ),
        Just("{\"stringUnit\":{\"state\":\"translated\",\"value\":\"x\"}}".to_string()),
        Just("{\"variations\":{\"plural\":{\"one\":".to_string()),
        Just("{\"@@locale\":\"en\",\"k\":".to_string()),
        Just("\"{n, plural, =0{a} other{{n} b}}\"".to_string()),
        Just("'{'".to_string()),
        Just("}}}".to_string()),
        Just("{\"k_one\":\"{{count}} x\",\"k_other\":".to_string()),
        Just("\"{{name}} {{n, number}} {{- html}}\"".to_string()),
        Just("\u{feff}namespace,key,plural,description,en,fr\r\n".to_string()),
        Just("Key;EN;pt_BR;xx-!!\n".to_string()),
        Just("ns,k,other,,\"a \"\"b\"\"\",'=1+1\n".to_string()),
        Just("\"unclosed,".to_string()),
        Just("{".to_string()),
        ".{0,8}",
    ];
    prop_oneof![
        proptest::collection::vec(any::<u8>(), 0..256),
        proptest::collection::vec(piece, 0..24).prop_map(|v| v.concat().into_bytes()),
    ]
}

const PATHS: [(Platform, &[&str]); 7] = [
    (Platform::Ios, &["Localizable.xcstrings"]),
    (
        Platform::Android,
        &["values/strings.xml", "values-fr/strings.xml"],
    ),
    (
        Platform::Kmp,
        &[
            "composeResources/values/strings.xml",
            "composeResources/values-b+zh+Hans/strings.xml",
        ],
    ),
    (Platform::Flutter, &["app_en.arb", "app_pt_BR.arb"]),
    (Platform::Json, &["en.json", "fr/common.json"]),
    (Platform::Web, &["locales/en/translation.json", "pl.json"]),
    (Platform::Sheet, &["strings.csv", "strings.xlsx"]),
];

proptest! {
    #![proptest_config(config())]

    #[test]
    fn import_never_panics(a in noisy(), b in noisy()) {
        for (platform, paths) in PATHS {
            let files: Vec<InFile> =
                paths.iter().zip([&a, &b]).map(|(p, bytes)| InFile { path: p.to_string(), bytes: bytes.clone() }).collect();
            let opts = ImportOptions { source_locale: Some("en".into()) };
            if let Ok(r) = import(platform, &files, &opts) {
                // Whatever was imported must export without panicking, to every platform.
                for to in Platform::ALL {
                    let eo = ExportOptions { source_locale: "en".into(), locales: vec!["en".into(), "fr".into(), "zh-Hans".into(), "pt-BR".into()], json: JsonOptions::default(), sheet: SheetOptions::default() };
                    let _ = export(to, &r.catalogs, &eo);
                    let csv = ExportOptions { sheet: SheetOptions { format: SheetFormat::Csv, title: String::new() }, ..eo };
                    let _ = export(to, &r.catalogs, &csv);
                }
            }
        }
    }
}
