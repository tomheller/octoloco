//! R4: the latest gh check result round-trips through SQLite; failures
//! keep only the typed error code.

use super::*;
use crate::db::open_in_memory;

const AT: &str = "2026-11-20T10:00:00Z";

fn ok_row() -> GhStatusRow {
    GhStatusRow {
        installed: true,
        authenticated: true,
        user_login: Some("octo-cat_initech".into()),
        scopes: vec!["repo".into(), "read:org".into()],
        has_read_org: true,
        rate_limits: vec![RateLimitRow {
            resource: "graphql".into(),
            remaining: 4990,
            limit: 5000,
            reset: 1_763_640_000,
        }],
        checked_at: AT.into(),
        error_code: None,
    }
}

fn all_text(conn: &Connection) -> String {
    conn.query_row(
        "SELECT COALESCE(user_login,'') || scopes || rate_limits || checked_at
                || COALESCE(error_code,'') FROM gh_status",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn load_is_none_when_nothing_stored() {
    let conn = open_in_memory().unwrap();
    assert_eq!(load_gh_status(&conn).unwrap(), None);
}

#[test]
fn success_round_trips_and_replaces_the_single_row() {
    let conn = open_in_memory().unwrap();
    store_gh_status(&conn, &ok_row()).unwrap();
    assert_eq!(load_gh_status(&conn).unwrap(), Some(ok_row()));
    let mut later = ok_row();
    later.checked_at = "2026-11-20T11:00:00Z".into();
    later.scopes = vec!["repo".into()];
    later.has_read_org = false;
    store_gh_status(&conn, &later).unwrap();
    assert_eq!(load_gh_status(&conn).unwrap(), Some(later));
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM gh_status", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn failure_keeps_only_the_error_code() {
    let conn = open_in_memory().unwrap();
    store_gh_status(&conn, &ok_row()).unwrap();
    let failed = GhStatusRow {
        authenticated: false,
        error_code: Some("NotAuthenticated".into()),
        ..ok_row()
    };
    store_gh_status(&conn, &failed).unwrap();
    let got = load_gh_status(&conn).unwrap().unwrap();
    assert_eq!(
        got,
        GhStatusRow {
            installed: true,
            authenticated: false,
            user_login: None,
            scopes: vec![],
            has_read_org: false,
            rate_limits: vec![],
            checked_at: AT.into(),
            error_code: Some("NotAuthenticated".into()),
        }
    );
}

#[test]
fn raw_output_and_credentials_are_refused_without_echo() {
    let conn = open_in_memory().unwrap();
    store_gh_status(&conn, &ok_row()).unwrap();
    let raw = "To get started with GitHub CLI, please run: gh auth login";
    let bad_rows = [
        GhStatusRow {
            error_code: Some(raw.into()),
            ..ok_row()
        },
        GhStatusRow {
            error_code: Some("ghs_q9z8".into()),
            ..ok_row()
        },
        GhStatusRow {
            error_code: Some("ghp_abc".into()),
            ..ok_row()
        },
        GhStatusRow {
            user_login: Some("ghs_q9z8_x".into()),
            ..ok_row()
        },
        GhStatusRow {
            scopes: vec!["ghs_q9z8".into()],
            ..ok_row()
        },
        GhStatusRow {
            scopes: vec!["ghp_abc123".into()],
            ..ok_row()
        },
        GhStatusRow {
            scopes: vec![raw.into()],
            ..ok_row()
        },
        GhStatusRow {
            checked_at: "ghs_q9z8".into(),
            ..ok_row()
        },
        GhStatusRow {
            rate_limits: vec![RateLimitRow {
                resource: "ghs_q9z8".into(),
                remaining: 0,
                limit: 0,
                reset: 0,
            }],
            ..ok_row()
        },
    ];
    for row in &bad_rows {
        let err = store_gh_status(&conn, row).unwrap_err();
        assert!(matches!(err, DbError::InvalidGhStatus { .. }), "{err:?}");
        let shown = format!("{err} {err:?}");
        assert!(
            !shown.contains("q9z8") && !shown.contains("gh auth"),
            "{shown}"
        );
    }
    // Nothing was written: the stored row is still the earlier success.
    assert_eq!(load_gh_status(&conn).unwrap(), Some(ok_row()));
    let text = all_text(&conn);
    assert!(!text.contains("q9z8") && !text.contains("gh auth"));
}

#[test]
fn db_methods_use_writer_and_reader() {
    let dir = std::env::temp_dir().join(format!("octoloco-ghs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    assert_eq!(db.gh_status().unwrap(), None);
    db.store_gh_status(&ok_row()).unwrap();
    assert_eq!(db.gh_status().unwrap(), Some(ok_row()));
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every GitHub token prefix, written out here so that dropping one from
/// the module's refusal list fails these tests.
const TOKEN_PREFIXES: [&str; 6] = ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"];

/// A fake token body, assembled at run time.
fn body(len: usize) -> String {
    "q7".repeat(len).chars().take(len).collect()
}

#[test]
fn refusal_list_is_exactly_the_six_token_prefixes() {
    assert_eq!(CREDENTIAL_PREFIXES.as_slice(), TOKEN_PREFIXES.as_slice());
}

#[test]
fn every_token_prefix_is_refused_in_every_free_text_field_without_echo() {
    let conn = open_in_memory().unwrap();
    store_gh_status(&conn, &ok_row()).unwrap();
    // 30 characters keep the login within 39; 36 is a real token body.
    let (login_body, long_body) = (body(30), body(36));
    for prefix in TOKEN_PREFIXES {
        let login_token = format!("{prefix}{login_body}");
        let token = format!("{prefix}{long_body}");
        let cases = [
            (
                "user_login",
                GhStatusRow {
                    user_login: Some(login_token.clone()),
                    ..ok_row()
                },
            ),
            (
                "scopes",
                GhStatusRow {
                    scopes: vec!["repo".into(), token.clone()],
                    ..ok_row()
                },
            ),
            (
                "rate_limits",
                GhStatusRow {
                    rate_limits: vec![RateLimitRow {
                        resource: token.clone(),
                        remaining: 1,
                        limit: 1,
                        reset: 1,
                    }],
                    ..ok_row()
                },
            ),
            (
                "error_code",
                GhStatusRow {
                    error_code: Some(token.clone()),
                    ..ok_row()
                },
            ),
        ];
        for (field, row) in &cases {
            let err = store_gh_status(&conn, row).unwrap_err();
            assert!(
                matches!(err, DbError::InvalidGhStatus { field: f, .. } if f == *field),
                "{prefix} in {field}: {err:?}"
            );
            let shown = format!("{err} {err:?}");
            assert!(
                !shown.contains(&login_body[..20]) && !shown.contains(prefix),
                "{prefix} in {field} echoed: {shown}"
            );
        }
    }
    assert_eq!(load_gh_status(&conn).unwrap(), Some(ok_row()));
    assert!(!all_text(&conn).contains(&login_body[..20]));
}

#[test]
fn short_emu_logins_are_stored_and_loaded_as_user_login() {
    let conn = open_in_memory().unwrap();
    for login in ["ghs_q9z8", "gho_abcdef123456"] {
        let row = GhStatusRow {
            user_login: Some(login.into()),
            ..ok_row()
        };
        store_gh_status(&conn, &row).unwrap();
        let got = load_gh_status(&conn).unwrap().unwrap();
        assert_eq!(got.user_login.as_deref(), Some(login));
    }
}
