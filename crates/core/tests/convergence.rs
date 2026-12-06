//! Convergence property test (PLAN.md Step 1): simulated devices make random edits; change files are
//! delivered partially, reordered and duplicated; after full delivery every device has an identical state,
//! equal to a naive fold over all records.

mod common;

use common::*;
use l10nkit_core::changefile::{is_change_file_name, parse_change_file};
use l10nkit_core::ids::{key_id, namespace_id, new_device_id};
use l10nkit_core::{Project, Status, Value};
use proptest::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};

const DEVICES: usize = 3;
const NAMES: [&str; 3] = ["home", "title", "save"];
const LOCS: [&str; 3] = ["en", "fr", "pt-BR"];

#[derive(Clone, Debug)]
enum Op {
    Edit {
        d: usize,
        k: usize,
        l: usize,
        v: u8,
    },
    Clear {
        d: usize,
        k: usize,
        l: usize,
    },
    AddKey {
        d: usize,
        k: usize,
    },
    Rename {
        d: usize,
        k: usize,
        v: u8,
    },
    Delete {
        d: usize,
        k: usize,
    },
    Status {
        d: usize,
        k: usize,
        l: usize,
        s: u8,
    },
    Resolve {
        d: usize,
        k: usize,
        l: usize,
        pick: u8,
    },
    Undo {
        d: usize,
    },
    Redo {
        d: usize,
    },
    Flush {
        d: usize,
    },
    Coalesce {
        d: usize,
    },
    Deliver {
        from: usize,
        to: usize,
        partial: bool,
    },
    Scan {
        d: usize,
    },
}

fn op() -> impl Strategy<Value = Op> {
    let d = 0..DEVICES;
    let k = 0..NAMES.len();
    let l = 0..LOCS.len();
    prop_oneof![
        4 => (d.clone(), k.clone(), l.clone(), 0u8..4).prop_map(|(d, k, l, v)| Op::Edit { d, k, l, v }),
        1 => (d.clone(), k.clone(), l.clone()).prop_map(|(d, k, l)| Op::Clear { d, k, l }),
        2 => (d.clone(), k.clone()).prop_map(|(d, k)| Op::AddKey { d, k }),
        1 => (d.clone(), k.clone(), 0u8..3).prop_map(|(d, k, v)| Op::Rename { d, k, v }),
        1 => (d.clone(), k.clone()).prop_map(|(d, k)| Op::Delete { d, k }),
        1 => (d.clone(), k.clone(), l.clone(), 0u8..3).prop_map(|(d, k, l, s)| Op::Status { d, k, l, s }),
        1 => (d.clone(), k.clone(), l.clone(), 0u8..4).prop_map(|(d, k, l, pick)| Op::Resolve { d, k, l, pick }),
        1 => d.clone().prop_map(|d| Op::Undo { d }),
        1 => d.clone().prop_map(|d| Op::Redo { d }),
        3 => d.clone().prop_map(|d| Op::Flush { d }),
        1 => d.clone().prop_map(|d| Op::Coalesce { d }),
        3 => (d.clone(), d.clone(), any::<bool>()).prop_map(|(from, to, partial)| Op::Deliver { from, to, partial }),
        2 => d.prop_map(|d| Op::Scan { d }),
    ]
}

/// Copies change files `from` → `to`. A partial delivery leaves the newest copied file cut in half,
/// as a cloud client still downloading it would.
fn deliver(from: &Path, to: &Path, partial: bool) {
    let Ok(devices) = fs::read_dir(from.join("changes")) else {
        return;
    };
    let mut copied: Vec<PathBuf> = Vec::new();
    for dev in devices.flatten() {
        let dest = to.join("changes").join(dev.file_name());
        fs::create_dir_all(&dest).unwrap();
        for f in fs::read_dir(dev.path()).unwrap().flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if !is_change_file_name(&name) {
                continue;
            }
            // A cloud client relays only files it has completely; a half-downloaded copy is never re-uploaded.
            let device = dev.file_name().to_string_lossy().to_string();
            if parse_change_file(&fs::read(f.path()).unwrap(), &device).is_err() {
                continue;
            }
            let target = dest.join(&name);
            let src_len = f.metadata().unwrap().len();
            // Copy when missing or when ours is a shorter (partial) copy.
            let have = fs::metadata(&target).map(|m| m.len()).ok();
            if have.is_none_or(|h| h < src_len) {
                fs::copy(f.path(), &target).unwrap();
                copied.push(target);
            }
        }
    }
    if partial && let Some(last) = copied.last() {
        let bytes = fs::read(last).unwrap();
        fs::write(last, &bytes[..bytes.len() / 2]).unwrap();
    }
}

fn run(ops: Vec<Op>) {
    let tmp = tempfile::tempdir().unwrap();
    let ids: Vec<String> = (0..DEVICES).map(|_| new_device_id()).collect();
    let first = Project::create(
        &tmp.path().join("f0"),
        "Sim",
        &tmp.path().join("d0"),
        &ids[0],
        "D0",
        "t",
    )
    .unwrap();
    let project_json = fs::read(first.folder.join("project.json")).unwrap();
    let mut devs = vec![first];
    for (i, id) in ids.iter().enumerate().skip(1) {
        let folder = tmp.path().join(format!("f{i}")).join("Sim.l10nkit");
        fs::create_dir_all(folder.join("changes")).unwrap();
        fs::write(folder.join("project.json"), &project_json).unwrap();
        devs.push(
            Project::open(
                &folder,
                &tmp.path().join(format!("d{i}")),
                id,
                &format!("D{i}"),
                "t",
            )
            .unwrap(),
        );
    }
    let ns = namespace_id("app", 0);
    let key = |k: usize| key_id(&ns, NAMES[k], 0);
    let status = |s: u8| [Status::AiDraft, Status::Translated, Status::Reviewed][s as usize % 3];

    for op in ops {
        match op {
            Op::Edit { d, k, l, v } => {
                let value = Value::text(format!("{}-{v}", NAMES[k]));
                devs[d]
                    .edit_cell(&key(k), LOCS[l], Some(value), status(v))
                    .unwrap();
            }
            Op::Clear { d, k, l } => {
                devs[d]
                    .edit_cell(&key(k), LOCS[l], None, Status::Translated)
                    .unwrap();
            }
            Op::AddKey { d, k } => {
                let ns_id = devs[d].add_namespace("app").unwrap();
                devs[d].add_key(&ns_id, NAMES[k]).unwrap();
            }
            Op::Rename { d, k, v } => {
                if devs[d].key(&key(k)).unwrap().is_some() {
                    devs[d]
                        .rename_key(&key(k), &format!("{}_{v}", NAMES[k]))
                        .unwrap();
                }
            }
            Op::Delete { d, k } => {
                devs[d].delete_key(&key(k)).unwrap();
            }
            Op::Status { d, k, l, s } => {
                devs[d].set_status(&key(k), LOCS[l], status(s)).unwrap();
            }
            Op::Resolve { d, k, l, pick } => {
                let heads = devs[d]
                    .heads(&format!("cell:{}:{}", key(k), LOCS[l]))
                    .unwrap();
                if heads.heads.len() > 1 {
                    let ids = heads.ids();
                    devs[d]
                        .resolve_conflict(&key(k), LOCS[l], &ids[pick as usize % ids.len()])
                        .unwrap();
                }
            }
            Op::Undo { d } => {
                devs[d].undo().unwrap();
            }
            Op::Redo { d } => {
                devs[d].redo().unwrap();
            }
            Op::Flush { d } => {
                devs[d].flush().unwrap();
            }
            Op::Coalesce { d } => {
                devs[d].flush().unwrap();
                devs[d].coalesce_own_files_above(2).unwrap();
            }
            Op::Deliver { from, to, partial } => {
                if from != to {
                    let (a, b) = (devs[from].folder.clone(), devs[to].folder.clone());
                    deliver(&a, &b, partial);
                }
            }
            Op::Scan { d } => {
                devs[d].scan().unwrap();
            }
        }
    }

    // Full delivery: flush everyone, then sync every folder with every other one, then scan.
    for p in devs.iter_mut() {
        p.flush().unwrap();
    }
    // The cloud propagates deletions made by coalescing: drop copies of files their owner deleted.
    for p in &devs {
        for q in &devs {
            let own = q.folder.join("changes").join(&q.device);
            let copy = p.folder.join("changes").join(&q.device);
            if p.device == q.device || !copy.exists() {
                continue;
            }
            for f in fs::read_dir(&copy).unwrap().flatten() {
                if !own.join(f.file_name()).exists() {
                    fs::remove_file(f.path()).unwrap();
                }
            }
        }
    }
    let union = tmp.path().join("union");
    fs::create_dir_all(union.join("changes")).unwrap();
    for p in &devs {
        deliver(&p.folder, &union, false);
    }
    for p in devs.iter_mut() {
        deliver(&union, &p.folder, false);
        let report = p.scan().unwrap();
        assert_eq!(report.incomplete, 0);
    }
    let expected = naive_dump(&all_records(&union));
    for p in &devs {
        assert_eq!(dump(p.conn()), expected);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: std::env::var("PROPTEST_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(128), ..ProptestConfig::default() })]

    #[test]
    fn devices_converge(ops in proptest::collection::vec(op(), 1..40)) {
        run(ops);
    }
}
