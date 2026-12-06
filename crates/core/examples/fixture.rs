//! Fixture generator and performance probe (PLAN.md Step 1, task 5, and section 9 targets).
//!
//! ```text
//! cargo run --release -p l10nkit-core --example fixture -- gen <parent-dir> <keys> <locales>
//! cargo run --release -p l10nkit-core --example fixture -- bench <project-folder> <data-dir>
//! ```

use l10nkit_core::changefile::{Header, write_change_file};
use l10nkit_core::ids::{format_stamp, key_id, namespace_id, new_device_id, new_random_id};
use l10nkit_core::query::{self, Filter, RowsQuery};
use l10nkit_core::record::{
    CellBody, KeyBody, LocaleBody, NsBody, Record, RecordType, SettingBody, Status, to_fields,
};
use l10nkit_core::{Project, Value, src_hash};
use std::path::Path;
use std::time::Instant;

const LOCALES: [&str; 30] = [
    "en", "fr", "de", "es", "it", "pt-BR", "pt-PT", "nl", "sv", "da", "nb", "fi", "pl", "cs", "ru",
    "uk", "tr", "ar", "he", "hi", "th", "vi", "id", "ms", "ja", "ko", "zh-Hans", "zh-Hant", "el",
    "ro",
];
const WORDS: [&str; 16] = [
    "account",
    "settings",
    "profile",
    "message",
    "upload",
    "download",
    "share",
    "delete",
    "confirm",
    "cancel",
    "network",
    "error",
    "welcome",
    "search",
    "notification",
    "payment",
];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("gen") => generate(
            Path::new(&args[2]),
            args[3].parse().unwrap(),
            args[4].parse().unwrap(),
        ),
        Some("bench") => bench(Path::new(&args[2]), Path::new(&args[3])),
        _ => eprintln!(
            "usage: fixture gen <parent> <keys> <locales> | fixture bench <folder> <data-dir>"
        ),
    }
}

fn generate(parent: &Path, keys: usize, locales: usize) {
    let t0 = Instant::now();
    let device = new_device_id();
    let folder = parent.join(format!("Fixture-{keys}x{locales}.l10nkit"));
    std::fs::create_dir_all(folder.join("changes")).unwrap();
    std::fs::write(
        folder.join("project.json"),
        format!("{{\"l10nkit\":1,\"project_id\":\"{}\"}}\n", new_random_id()),
    )
    .unwrap();
    let dir = folder.join("changes").join(&device);
    let header = Header {
        l10nkit: 1,
        device: device.clone(),
        author: "Fixture".into(),
        app: "fixture".into(),
    };
    let stamp = std::cell::Cell::new(0x0190_0000_0000_0000u64);
    let tick = || {
        stamp.set(stamp.get() + 1);
        stamp.get()
    };
    let next = || format!("{}-{device}", format_stamp(tick()));
    let ns = namespace_id("Localizable", 0);
    let mut meta = vec![
        Record::build(
            RecordType::Ns,
            next(),
            vec![],
            to_fields(&NsBody {
                ns: ns.clone(),
                name: "Localizable".into(),
                ..Default::default()
            }),
        )
        .unwrap(),
        Record::build(
            RecordType::Setting,
            next(),
            vec![],
            to_fields(&SettingBody {
                name: "source_locale".into(),
                value: "en".into(),
            }),
        )
        .unwrap(),
    ];
    for loc in LOCALES.iter().take(locales) {
        meta.push(
            Record::build(
                RecordType::Locale,
                next(),
                vec![],
                to_fields(&LocaleBody {
                    loc: loc.to_string(),
                    del: false,
                }),
            )
            .unwrap(),
        );
    }
    let names: Vec<String> = (0..keys)
        .map(|i| {
            format!(
                "{}.{}_{i}",
                WORDS[i % WORDS.len()],
                WORDS[(i / WORDS.len()) % WORDS.len()]
            )
        })
        .collect();
    for (i, name) in names.iter().enumerate() {
        let mut body = KeyBody::new(
            key_id(&ns, name, 0),
            ns.clone(),
            name.clone(),
            i as i64 * 1024,
        );
        body.desc = (i % 5 == 0).then(|| format!("Shown on the {} screen", WORDS[i % WORDS.len()]));
        meta.push(Record::build(RecordType::Key, next(), vec![], to_fields(&body)).unwrap());
    }
    let lines: Vec<String> = meta.iter().map(|r| r.line.clone()).collect();
    write_change_file(&dir, tick(), &header, &lines).unwrap();
    for (li, loc) in LOCALES.iter().take(locales).enumerate() {
        let mut lines = Vec::with_capacity(keys);
        for (i, name) in names.iter().enumerate() {
            // Leave some gaps so "missing" has work to do.
            if li > 0 && (i + li) % 17 == 0 {
                continue;
            }
            let source = Value::text(format!(
                "The {} {} number {{count}} for {i}",
                WORDS[i % 16],
                WORDS[(i * 7) % 16]
            ));
            let value = if li == 0 {
                source.clone()
            } else {
                Value::text(format!(
                    "[{loc}] {} {} {{count}} #{i}",
                    WORDS[(i + li) % 16],
                    WORDS[(i * 3) % 16]
                ))
            };
            let body = CellBody {
                key: key_id(&ns, name, 0),
                loc: loc.to_string(),
                value: Some(value),
                status: [Status::Translated, Status::Reviewed, Status::AiDraft][(i + li) % 3],
                src: (li > 0 && i % 11 != 0).then(|| src_hash(&source)),
                extra: None,
            };
            lines.push(
                Record::build(RecordType::Cell, next(), vec![], to_fields(&body))
                    .unwrap()
                    .line,
            );
        }
        write_change_file(&dir, tick(), &header, &lines).unwrap();
    }
    println!("generated {} in {:.1?}", folder.display(), t0.elapsed());
}

fn bench(folder: &Path, data: &Path) {
    let device = new_device_id();
    let t0 = Instant::now();
    let mut p = Project::open(folder, data, &device, "Bench", "bench").unwrap();
    let report = p.scan().unwrap();
    println!(
        "full re-index: {} files in {:.2?}",
        report.ingested,
        t0.elapsed()
    );
    let size = std::fs::metadata(p.db_path()).map(|m| m.len()).unwrap_or(0);
    println!("index size: {:.0} MB", size as f64 / 1e6);
    drop(p);
    let t0 = Instant::now();
    let mut p = Project::open(folder, data, &device, "Bench", "bench").unwrap();
    p.scan().unwrap();
    let page = query::rows(
        p.conn(),
        &RowsQuery {
            target: "fr".into(),
            limit: 200,
            ..Default::default()
        },
    )
    .unwrap();
    println!(
        "open indexed project + first page: {:.2?} ({} rows)",
        t0.elapsed(),
        page.total
    );
    let time = |label: &str, q: RowsQuery| {
        let t = Instant::now();
        let page = query::rows(p.conn(), &q).unwrap();
        println!("{label}: {:.1?} ({} matches)", t.elapsed(), page.total);
    };
    let base = || RowsQuery {
        target: "de".into(),
        limit: 200,
        ..Default::default()
    };
    time(
        "page at offset 40000",
        RowsQuery {
            offset: 40_000,
            ..base()
        },
    );
    time(
        "filter missing",
        RowsQuery {
            filters: vec![Filter::Missing],
            ..base()
        },
    );
    time(
        "filter outdated",
        RowsQuery {
            filters: vec![Filter::Outdated],
            ..base()
        },
    );
    time(
        "filter ai_draft+conflict",
        RowsQuery {
            filters: vec![Filter::AiDraft, Filter::Conflict],
            ..base()
        },
    );
    time(
        "sort by name",
        RowsQuery {
            sort: query::Sort::Name,
            ..base()
        },
    );
    time(
        "search 'payment'",
        RowsQuery {
            search: Some("payment".into()),
            ..base()
        },
    );
    time(
        "search 'number 4242'",
        RowsQuery {
            search: Some("number 4242".into()),
            ..base()
        },
    );
    time(
        "search 'xq'",
        RowsQuery {
            search: Some("xq".into()),
            ..base()
        },
    );
    let t = Instant::now();
    query::locale_stats(p.conn()).unwrap();
    println!("locale stats: {:.1?}", t.elapsed());
    let key = key_id(&namespace_id("Localizable", 0), "account.account_0", 0);
    let t = Instant::now();
    p.edit_cell(&key, "fr", Some(Value::text("edited")), Status::Translated)
        .unwrap();
    println!("single edit: {:.1?}", t.elapsed());
    let t = Instant::now();
    p.flush().unwrap();
    println!("flush: {:.1?}", t.elapsed());
}
