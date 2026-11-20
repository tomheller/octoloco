//! #93 (U11): `mark_pr_viewed` writes `last_viewed_at` (now) and
//! `last_viewed_sha` through the db viewed write; it is registered and in
//! the committed bindings; a bad sha is a typed error that writes nothing.

use super::*;
use std::path::PathBuf;

const PR: &str = "PR_kwDOViewedCmd0001";
const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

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
    let dir = std::env::temp_dir().join(format!("octoloco-a93-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    TempDb { db, dir }
}

fn viewed(db: &Db) -> Option<(Option<String>, Option<String>)> {
    use rusqlite::OptionalExtension;
    db.read(|c| {
        Ok(c.query_row(
            "SELECT last_viewed_at, last_viewed_sha FROM pr_local_state WHERE pr_id = ?1",
            [PR],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
    })
    .unwrap()
}

#[test]
fn u11_mark_pr_viewed_writes_now_and_the_given_sha() {
    let t = temp_db("now");
    let before = now_iso();
    mark_pr_viewed_with(&t.db, PR, &SHA.to_ascii_uppercase()).unwrap();
    let after = now_iso();
    let (at, sha) = viewed(&t.db).expect("row written");
    let at = at.expect("last_viewed_at set");
    assert!(before <= at && at <= after, "{before} <= {at} <= {after}");
    assert_eq!(sha.as_deref(), Some(SHA));
}

#[test]
fn u11_mark_pr_viewed_at_passes_time_and_sha_through_to_the_db_write() {
    let t = temp_db("at");
    mark_pr_viewed_at(&t.db, PR, SHA, "2026-11-20T09:00:00Z").unwrap();
    assert_eq!(
        viewed(&t.db),
        Some((Some("2026-11-20T09:00:00Z".into()), Some(SHA.into())))
    );
}

#[test]
fn u11_bad_sha_is_a_typed_error_and_writes_nothing() {
    let t = temp_db("badsha");
    for bad in [
        "",
        "abc",
        "zz23456789abcdef0123456789abcdef01234567",
        &SHA[..39],
    ] {
        assert_eq!(
            mark_pr_viewed_with(&t.db, PR, bad),
            Err(MarkViewedError::BadSha),
            "{bad:?}"
        );
    }
    assert_eq!(viewed(&t.db), None);
    assert_eq!(
        mark_pr_viewed_with(&t.db, "not a node id", SHA),
        Err(MarkViewedError::BadPrId)
    );
    let json = serde_json::to_string(&MarkViewedError::BadSha).unwrap();
    assert_eq!(json, "\"BadSha\"");
}

#[test]
fn u11_mark_pr_viewed_is_registered_and_in_the_committed_bindings() {
    let path = std::env::temp_dir().join(format!(
        "octoloco-a93-viewed-registered-{}.ts",
        std::process::id()
    ));
    crate::ipc_builder()
        .export(specta_typescript::Typescript::default(), &path)
        .expect("export");
    let fresh = std::fs::read_to_string(&path).expect("read");
    let _ = std::fs::remove_file(&path);
    let committed = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(crate::BINDINGS_PATH),
    )
    .expect("read committed bindings");
    for ts in [&fresh, &committed] {
        for needle in [
            "markPrViewed: (prId: string, headSha: string",
            "(\"mark_pr_viewed\"",
            "export type MarkViewedError =",
            "\"BadSha\" | ",
            "\"BadPrId\" | ",
        ] {
            assert!(ts.contains(needle), "{needle} missing from bindings");
        }
    }
    assert_eq!(fresh, committed, "run UPDATE_BINDINGS=1 cargo test");
}
