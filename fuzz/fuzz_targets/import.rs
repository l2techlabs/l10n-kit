//! Imports arbitrary bytes as a file of every format, then exports the result to every platform.
//! Neither step may panic: imported files come from users' projects and teammates.
#![no_main]

use l10nkit_formats::{
    ExportOptions, ImportOptions, InFile, JsonOptions, Platform, SheetFormat, SheetOptions, export,
    import,
};
use libfuzzer_sys::fuzz_target;

/// A path each platform reads, so the bytes reach its parser.
fn path(platform: Platform, variant: u8) -> &'static str {
    match (platform, variant % 2) {
        (Platform::Ios, _) => "Localizable.xcstrings",
        (Platform::Android | Platform::Kmp, 0) => "values/strings.xml",
        (Platform::Android | Platform::Kmp, _) => "values-fr/strings.xml",
        (Platform::Flutter, _) => "app_en.arb",
        (Platform::Json, _) => "en.json",
        (Platform::Web, _) => "en/translation.json",
        (Platform::Sheet, 0) => "strings.csv",
        (Platform::Sheet, _) => "strings.xlsx",
    }
}

fuzz_target!(|data: &[u8]| {
    let [selector, variant, bytes @ ..] = data else {
        return;
    };
    let platform = Platform::ALL[*selector as usize % Platform::ALL.len()];
    let file = InFile {
        path: path(platform, *variant).to_string(),
        bytes: bytes.to_vec(),
    };
    let opts = ImportOptions {
        source_locale: Some("en".into()),
    };
    let Ok(result) = import(platform, &[file], &opts) else {
        return;
    };
    let mut locales: Vec<String> = result
        .catalogs
        .iter()
        .flat_map(|c| c.locales.iter().cloned())
        .collect();
    locales.sort();
    locales.dedup();
    let opts = ExportOptions {
        source_locale: "en".into(),
        locales,
        json: JsonOptions::default(),
        sheet: SheetOptions {
            format: if *variant % 2 == 0 {
                SheetFormat::Csv
            } else {
                SheetFormat::Xlsx
            },
            title: String::new(),
        },
    };
    for target in Platform::ALL {
        let _ = export(target, &result.catalogs, &opts);
    }
});
