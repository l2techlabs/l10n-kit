mod common;

use common::*;
use l10nkit_core::changefile::{Header, write_change_file};
use l10nkit_core::ids::new_device_id;
use l10nkit_core::query::{self, Filter, RowsQuery};
use l10nkit_core::{Project, Status, Value};
use serde_json::json;
use std::fs;
use std::path::Path;

fn open(folder: &Path, data: &Path, device: &str) -> Project {
    let mut p = Project::open(folder, data, device, "Tester", "0.1.0").unwrap();
    p.scan().unwrap();
    p
}

fn setup() -> (tempfile::TempDir, Project) {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data-a");
    let p = Project::create(tmp.path(), "Demo", &data, &new_device_id(), "Ada", "0.1.0").unwrap();
    (tmp, p)
}

#[test]
fn edit_query_undo_redo() {
    let (_tmp, mut p) = setup();
    p.set_setting("source_locale", json!("en")).unwrap();
    p.set_locale("en", true).unwrap();
    p.set_locale("fr", true).unwrap();
    let ns = p.add_namespace("Localizable").unwrap();
    let home = p.add_key(&ns, "home").unwrap();
    let bye = p.add_key(&ns, "bye").unwrap();
    p.edit_cell(&home, "en", Some(Value::text("Home")), Status::Translated)
        .unwrap();
    p.edit_cell(&bye, "en", Some(Value::text("Bye")), Status::Translated)
        .unwrap();
    p.edit_cell(&home, "fr", Some(Value::text("Accueil")), Status::AiDraft)
        .unwrap();

    let q = |filters: Vec<Filter>, search: Option<&str>| RowsQuery {
        ns: Some(ns.clone()),
        target: "fr".into(),
        filters,
        search: search.map(str::to_string),
        offset: 0,
        limit: 50,
        ..Default::default()
    };
    let page = query::rows(p.conn(), &q(vec![], None)).unwrap();
    assert_eq!(page.total, 2);
    assert_eq!(page.rows[0].name, "home");
    assert_eq!(page.rows[0].status, Some(Status::AiDraft));
    assert_eq!(
        query::rows(p.conn(), &q(vec![Filter::Missing], None))
            .unwrap()
            .rows[0]
            .name,
        "bye"
    );
    assert_eq!(
        query::rows(p.conn(), &q(vec![Filter::AiDraft], None))
            .unwrap()
            .total,
        1
    );
    assert_eq!(
        query::rows(p.conn(), &q(vec![], Some("accu")))
            .unwrap()
            .total,
        1
    );
    assert_eq!(
        query::rows(p.conn(), &q(vec![], Some("by"))).unwrap().total,
        1
    );
    assert_eq!(
        query::rows(p.conn(), &q(vec![], Some("zzzz")))
            .unwrap()
            .total,
        0
    );

    // Changing the source makes the translation outdated; reviewing makes it current again.
    p.edit_cell(
        &home,
        "en",
        Some(Value::text("Home page")),
        Status::Translated,
    )
    .unwrap();
    assert_eq!(
        query::rows(p.conn(), &q(vec![Filter::Outdated], None))
            .unwrap()
            .total,
        1
    );
    p.set_status(&home, "fr", Status::Reviewed).unwrap();
    assert_eq!(
        query::rows(p.conn(), &q(vec![Filter::Outdated], None))
            .unwrap()
            .total,
        0
    );
    assert_eq!(
        query::rows(p.conn(), &q(vec![Filter::Reviewed], None))
            .unwrap()
            .total,
        1
    );

    // Undo the review, then the source change; redo the source change.
    p.undo().unwrap();
    assert_eq!(
        p.cell(&home, "fr").unwrap().unwrap().status,
        Status::AiDraft
    );
    p.undo().unwrap();
    assert_eq!(
        p.cell(&home, "en").unwrap().unwrap().value,
        Some(Value::text("Home"))
    );
    p.redo().unwrap();
    assert_eq!(
        p.cell(&home, "en").unwrap().unwrap().value,
        Some(Value::text("Home page"))
    );

    // Undo a key creation hides the key.
    let tmp_key = p.add_key(&ns, "temp").unwrap();
    assert!(!p.key(&tmp_key).unwrap().unwrap().del);
    p.undo().unwrap();
    assert!(p.key(&tmp_key).unwrap().unwrap().del);

    // Rename keeps the id and translations.
    p.rename_key(&home, "home_title").unwrap();
    let detail = query::key_detail(p.conn(), &home).unwrap().unwrap();
    assert_eq!(detail.key.name, "home_title");
    assert_eq!(detail.cells.len(), 2);
    assert!(!detail.history.is_empty());

    let stats = query::locale_stats(p.conn()).unwrap();
    assert_eq!(stats.iter().find(|s| s.code == "fr").unwrap().filled, 1);
}

#[test]
fn batch_undo_with_repeated_entity() {
    let (_tmp, mut p) = setup();
    let ns = p.add_namespace("app").unwrap();
    let k = p.add_key(&ns, "a").unwrap();
    let cell = |v: &str| {
        l10nkit_core::Edit::Cell(l10nkit_core::CellBody {
            key: k.clone(),
            loc: "en".into(),
            value: Some(Value::text(v)),
            status: Status::Translated,
            src: None,
            extra: None,
        })
    };
    p.apply(vec![cell("one")]).unwrap();
    p.apply(vec![cell("two"), cell("three")]).unwrap();
    assert_eq!(
        p.cell(&k, "en").unwrap().unwrap().value,
        Some(Value::text("three"))
    );
    p.undo().unwrap();
    assert_eq!(
        p.cell(&k, "en").unwrap().unwrap().value,
        Some(Value::text("one"))
    );
}

#[test]
fn flush_rebuild_and_two_devices() {
    let tmp = tempfile::tempdir().unwrap();
    let dev_a = new_device_id();
    let dev_b = new_device_id();
    let mut a = Project::create(
        tmp.path(),
        "Shared",
        &tmp.path().join("data-a"),
        &dev_a,
        "Ada",
        "0.1.0",
    )
    .unwrap();
    let folder = a.folder.clone();
    let ns = a.add_namespace("app").unwrap();
    let k = a.add_key(&ns, "title").unwrap();
    a.edit_cell(&k, "fr", Some(Value::text("Titre")), Status::Translated)
        .unwrap();
    assert!(a.has_pending().unwrap());
    a.flush().unwrap().unwrap();
    assert!(!a.has_pending().unwrap());

    // B joins and builds its index from the folder.
    let mut b = open(&folder, &tmp.path().join("data-b"), &dev_b);
    assert_eq!(dump(a.conn()), dump(b.conn()));

    // Same-cell concurrent edits: both show a conflict and the same current value.
    a.edit_cell(&k, "fr", Some(Value::text("Titre A")), Status::Translated)
        .unwrap();
    b.edit_cell(&k, "fr", Some(Value::text("Titre B")), Status::Translated)
        .unwrap();
    a.flush().unwrap();
    b.flush().unwrap();
    a.scan().unwrap();
    b.scan().unwrap();
    assert_eq!(dump(a.conn()), dump(b.conn()));
    let detail = query::key_detail(a.conn(), &k).unwrap().unwrap();
    let fr = detail.cells.iter().find(|c| c.loc == "fr").unwrap();
    assert!(fr.conflict);
    assert_eq!(fr.heads.len(), 2);
    assert_eq!(fr.value, fr.heads[0].value, "the later edit shows");

    // Resolving writes a new version over both heads.
    let pick = fr
        .heads
        .iter()
        .find(|h| h.value == Some(Value::text("Titre A")))
        .unwrap()
        .id
        .clone();
    a.resolve_conflict(&k, "fr", &pick).unwrap();
    a.flush().unwrap();
    b.scan().unwrap();
    assert_eq!(dump(a.conn()), dump(b.conn()));
    assert_eq!(
        b.cell(&k, "fr").unwrap().unwrap().value,
        Some(Value::text("Titre A"))
    );
    assert!(
        !query::key_detail(b.conn(), &k)
            .unwrap()
            .unwrap()
            .cells
            .iter()
            .any(|c| c.conflict)
    );

    // Rebuild equivalence: delete the index, re-ingest, same state.
    let before = dump(b.conn());
    let db = b.db_path().to_path_buf();
    drop(b);
    for ext in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(format!("{}{ext}", db.display()));
    }
    let b = open(&folder, &tmp.path().join("data-b"), &dev_b);
    assert_eq!(dump(b.conn()), before);
    assert_eq!(dump(b.conn()), naive_dump(&all_records(&folder)));
}

#[test]
fn crash_between_flush_steps_loses_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dev = new_device_id();
    let data = tmp.path().join("data");
    let mut p = Project::create(tmp.path(), "Crash", &data, &dev, "Ada", "0.1.0").unwrap();
    let folder = p.folder.clone();
    let ns = p.add_namespace("app").unwrap();
    let k = p.add_key(&ns, "x").unwrap();
    p.edit_cell(&k, "de", Some(Value::text("X")), Status::Translated)
        .unwrap();

    // Simulate a crash after the file was written but before pending rows were cleared:
    // write the pending lines ourselves, then reopen with the index still marking them pending.
    let lines: Vec<String> = {
        let mut stmt = p
            .conn()
            .prepare("SELECT line FROM version WHERE pending = 1 ORDER BY id")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let header = Header {
        l10nkit: 1,
        device: dev.clone(),
        author: "Ada".into(),
        app: "0.1.0".into(),
    };
    write_change_file(&folder.join("changes").join(&dev), 1, &header, &lines).unwrap();
    drop(p);

    let mut p = open(&folder, &data, &dev);
    assert!(p.has_pending().unwrap());
    p.flush().unwrap(); // writes the same records again: harmless duplicates
    let state = dump(p.conn());
    assert_eq!(state, naive_dump(&all_records(&folder)));
    assert_eq!(
        p.cell(&k, "de").unwrap().unwrap().value,
        Some(Value::text("X"))
    );

    // A crash before the file was written: pending rows survive in the index and flush on startup.
    p.edit_cell(&k, "de", Some(Value::text("Y")), Status::Translated)
        .unwrap();
    drop(p);
    let mut p = open(&folder, &data, &dev);
    p.flush().unwrap();
    let other = open(&folder, &tmp.path().join("data-other"), &new_device_id());
    assert_eq!(
        other.cell(&k, "de").unwrap().unwrap().value,
        Some(Value::text("Y"))
    );
}

#[test]
fn incomplete_file_is_skipped_then_ingested() {
    let tmp = tempfile::tempdir().unwrap();
    let dev_a = new_device_id();
    let mut a = Project::create(
        tmp.path(),
        "Sync",
        &tmp.path().join("data-a"),
        &dev_a,
        "Ada",
        "0.1.0",
    )
    .unwrap();
    let folder = a.folder.clone();
    let ns = a.add_namespace("app").unwrap();
    a.add_key(&ns, "k").unwrap();
    let path = a.flush().unwrap().unwrap();
    let full = fs::read(&path).unwrap();
    fs::write(&path, &full[..full.len() / 2]).unwrap();

    let mut b = Project::open(
        &folder,
        &tmp.path().join("data-b"),
        &new_device_id(),
        "Bo",
        "0.1.0",
    )
    .unwrap();
    let r = b.scan().unwrap();
    assert_eq!((r.ingested, r.incomplete), (0, 1));
    fs::write(&path, &full).unwrap();
    let r = b.scan().unwrap();
    assert_eq!((r.ingested, r.incomplete), (1, 0));
    assert_eq!(dump(a.conn()), dump(b.conn()));
}

#[test]
fn coalescing_keeps_state() {
    let tmp = tempfile::tempdir().unwrap();
    let dev = new_device_id();
    let data = tmp.path().join("data");
    let mut p = Project::create(tmp.path(), "Many", &data, &dev, "Ada", "0.1.0").unwrap();
    let folder = p.folder.clone();
    let ns = p.add_namespace("app").unwrap();
    let k = p.add_key(&ns, "k").unwrap();
    for i in 0..60 {
        p.edit_cell(
            &k,
            "fr",
            Some(Value::text(format!("v{i}"))),
            Status::Translated,
        )
        .unwrap();
        p.flush().unwrap();
    }
    let before = naive_dump(&all_records(&folder));
    assert_eq!(p.coalesce_own_files().unwrap(), 60);
    assert_eq!(
        fs::read_dir(folder.join("changes").join(&dev))
            .unwrap()
            .count(),
        1
    );
    assert_eq!(naive_dump(&all_records(&folder)), before);
    let fresh = open(&folder, &tmp.path().join("data-2"), &new_device_id());
    assert_eq!(dump(fresh.conn()), before);
}

#[test]
fn newer_format_opens_read_only() {
    let tmp = tempfile::tempdir().unwrap();
    let folder = tmp.path().join("Future.l10nkit");
    fs::create_dir_all(folder.join("changes")).unwrap();
    fs::write(
        folder.join("project.json"),
        r#"{"l10nkit":2,"project_id":"00112233445566778899aabbccddeeff"}"#,
    )
    .unwrap();
    let mut p = Project::open(
        &folder,
        &tmp.path().join("d"),
        &new_device_id(),
        "A",
        "0.1.0",
    )
    .unwrap();
    assert!(p.read_only);
    assert!(p.set_locale("fr", true).is_err());
}
