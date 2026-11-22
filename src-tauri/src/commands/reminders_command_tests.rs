//! I14 (#134): typed reminder commands set, clear and inspect local due times.

use super::*;
use std::path::PathBuf;

const PR: &str = "PR_kwDOReminderCmd0001";
const DUE: &str = "2026-11-23T09:00:00Z";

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
    let dir = std::env::temp_dir().join(format!("octoloco-a134-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    TempDb { db, dir }
}

#[test]
fn i14_reminder_commands_set_replace_inspect_and_clear_values() {
    let t = temp_db("roundtrip");
    assert_eq!(get_pr_reminder_with(&t.db, PR).unwrap(), None);
    set_pr_reminder_with(&t.db, PR, DUE).unwrap();
    assert_eq!(
        get_pr_reminder_with(&t.db, PR).unwrap().as_deref(),
        Some(DUE)
    );
    let another = "PR_kwDOReminderCmd0002";
    let later = "2026-11-24T09:00:00Z";
    set_pr_reminder_with(&t.db, PR, later).unwrap();
    set_pr_reminder_with(&t.db, another, DUE).unwrap();
    assert_eq!(
        get_pr_reminder_with(&t.db, PR).unwrap().as_deref(),
        Some(later)
    );
    assert_eq!(
        list_pr_reminders_with(&t.db).unwrap(),
        vec![
            PrReminder {
                pr_id: another.into(),
                due_at: DUE.into(),
            },
            PrReminder {
                pr_id: PR.into(),
                due_at: later.into(),
            }
        ]
    );
    clear_pr_reminder_with(&t.db, PR).unwrap();
    assert_eq!(get_pr_reminder_with(&t.db, PR).unwrap(), None);
    clear_pr_reminder_with(&t.db, PR).unwrap();
}

#[test]
fn i14_bad_values_are_typed_and_do_not_echo_input() {
    let t = temp_db("invalid");
    let secret = "not a node id; do not echo";
    assert_eq!(
        set_pr_reminder_with(&t.db, secret, DUE),
        Err(ReminderError::BadPrId)
    );
    assert_eq!(
        get_pr_reminder_with(&t.db, secret),
        Err(ReminderError::BadPrId)
    );
    assert_eq!(
        clear_pr_reminder_with(&t.db, secret),
        Err(ReminderError::BadPrId)
    );
    let bad_time = "sensitive invalid timestamp";
    assert_eq!(
        set_pr_reminder_with(&t.db, PR, bad_time),
        Err(ReminderError::BadTime)
    );
    for error in [ReminderError::BadPrId, ReminderError::BadTime] {
        let encoded = serde_json::to_string(&error).unwrap();
        assert!(!encoded.contains(secret));
        assert!(!encoded.contains(bad_time));
    }
}

#[test]
fn i14_reminder_commands_do_not_create_or_change_disposition_state() {
    let t = temp_db("disposition");
    let before =
        t.db.read(|connection| {
            Ok(connection.query_row(
                "SELECT count(*) FROM pr_local_state WHERE pr_id = ?1",
                [PR],
                |row| row.get::<_, i64>(0),
            )?)
        })
        .unwrap();
    set_pr_reminder_with(&t.db, PR, DUE).unwrap();
    let after =
        t.db.read(|connection| {
            Ok(connection.query_row(
                "SELECT count(*) FROM pr_local_state WHERE pr_id = ?1",
                [PR],
                |row| row.get::<_, i64>(0),
            )?)
        })
        .unwrap();
    assert_eq!(before, after);
}

#[test]
fn i14_reminder_commands_are_registered_in_the_bindings() {
    let path =
        std::env::temp_dir().join(format!("octoloco-a134-bindings-{}.ts", std::process::id()));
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
        for name in [
            "setPrReminder",
            "clearPrReminder",
            "getPrReminder",
            "listPrReminders",
        ] {
            assert!(bindings.contains(name), "{name} missing from bindings");
        }
        assert!(bindings.contains("export type ReminderError ="));
    }
    assert_eq!(fresh, committed, "run UPDATE_BINDINGS=1 cargo test");
}
