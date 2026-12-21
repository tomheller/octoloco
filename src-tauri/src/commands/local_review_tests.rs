//! D9 (#132): local review commands round-trip values, reject malformed ids
//! without echoing them, and are present in the generated IPC bindings.

use super::*;
use std::{path::PathBuf, time::SystemTime};

const PR: &str = "PR_kwDOLocalReview0001";

struct TempDb {
    db: Db,
    dir: PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn temp_db(tag: &str) -> TempDb {
    let dir = std::env::temp_dir().join(format!(
        "octoloco-a132-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    TempDb { db, dir }
}

#[test]
fn d9_note_command_round_trips_and_empty_body_clears() {
    let t = temp_db("note");
    assert_eq!(get_pr_note_with(&t.db, PR).unwrap(), None);
    set_pr_note_with(&t.db, PR, "review the migration").unwrap();
    assert_eq!(
        get_pr_note_with(&t.db, PR).unwrap().as_deref(),
        Some("review the migration")
    );
    set_pr_note_with(&t.db, PR, "").unwrap();
    assert_eq!(get_pr_note_with(&t.db, PR).unwrap(), None);
}

#[test]
fn d9_checklist_command_round_trips_order_and_checked_state() {
    let t = temp_db("checklist");
    let items = vec![
        ChecklistEntry {
            label: "read diff".into(),
            checked: true,
        },
        ChecklistEntry {
            label: "run focused tests".into(),
            checked: false,
        },
    ];
    set_pr_checklist_with(&t.db, PR, items.clone()).unwrap();
    assert_eq!(get_pr_checklist_with(&t.db, PR).unwrap(), items);
    set_pr_checklist_with(&t.db, PR, vec![]).unwrap();
    assert!(get_pr_checklist_with(&t.db, PR).unwrap().is_empty());
}

#[test]
fn d9_invalid_ids_and_values_return_typed_errors_without_echoing_input() {
    let t = temp_db("invalid");
    let secret = "not a node id; do not echo";
    for result in [
        set_pr_note_with(&t.db, secret, "body").map(|_| ()),
        get_pr_note_with(&t.db, secret).map(|_| ()),
        set_pr_checklist_with(&t.db, secret, vec![]),
        get_pr_checklist_with(&t.db, secret).map(|_| ()),
    ] {
        assert_eq!(result, Err(LocalReviewError::BadPrId));
        let encoded = serde_json::to_string(&result.unwrap_err()).unwrap();
        assert!(!encoded.contains(secret));
    }
    assert_eq!(
        set_pr_note_with(&t.db, PR, &"x".repeat(db::notes::MAX_NOTE_LEN + 1)),
        Err(LocalReviewError::InvalidNote)
    );
    assert_eq!(
        set_pr_checklist_with(
            &t.db,
            PR,
            vec![ChecklistEntry {
                label: "  ".into(),
                checked: false
            }]
        ),
        Err(LocalReviewError::InvalidChecklist)
    );
}

#[test]
fn d9_commands_are_registered_and_generated_bindings_are_current() {
    let path =
        std::env::temp_dir().join(format!("octoloco-a132-bindings-{}.ts", std::process::id()));
    crate::ipc_builder()
        .export(specta_typescript::Typescript::default(), &path)
        .expect("export bindings");
    let fresh = std::fs::read_to_string(&path).expect("read fresh bindings");
    let _ = std::fs::remove_file(&path);
    let committed = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(crate::BINDINGS_PATH),
    )
    .expect("read committed bindings");
    for bindings in [&fresh, &committed] {
        for name in ["getPrNote", "setPrNote", "getPrChecklist", "setPrChecklist"] {
            assert!(bindings.contains(name), "{name} missing from bindings");
        }
        assert!(bindings.contains("export type LocalReviewError ="));
        assert!(bindings.contains("export type ChecklistEntry ="));
    }
    assert_eq!(fresh, committed, "run UPDATE_BINDINGS=1 cargo test");
}
