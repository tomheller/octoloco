//! D8: Enterprise Managed User logins are accepted for the account and
//! participants; org names stay on the strict GitHub login allow-list.

use super::*;
use crate::db::open_in_memory;
use crate::db::orgs::{list_orgs, upsert_viewer_orgs};

const EMU: &str = "octo-cat_initech";

#[test]
fn account_login_accepts_emu() {
    assert!(is_account_login(EMU));
    assert!(is_account_login("octocat"));
    assert!(is_account_login("a_1"));
}

#[test]
fn account_login_refuses_bad_shapes() {
    let long = format!("{}_corp", "a".repeat(35)); // 40 chars
    for bad in [
        "a_b_c", "_x", "x_", "a-_corp", "a _corp", "a_co rp", " ", "a:b", "a_b:c", "", &long,
    ] {
        assert!(!is_account_login(bad), "{bad:?} accepted");
    }
    assert!(is_account_login(&long[1..]), "39 chars must pass");
}

#[test]
fn github_login_stays_strict() {
    assert!(!is_github_login(EMU));
    assert!(!is_github_login("a_b"));
}

#[test]
fn participant_key_accepts_emu_user() {
    let p = ParticipantRow::User {
        login: "Octo-Cat_Initech".into(),
        role: UserRole::Author,
    };
    let (login, _, is_team) = participant_key(&p).unwrap();
    assert_eq!(login, EMU);
    assert!(!is_team);
    let bot = ParticipantRow::User {
        login: "dependabot[bot]".into(),
        role: UserRole::Author,
    };
    assert!(participant_key(&bot).is_ok());
    let team = ParticipantRow::TeamReviewRequest {
        org: "acme_corp".into(),
        slug: "core".into(),
    };
    assert!(participant_key(&team).is_err());
}

#[test]
fn upsert_viewer_orgs_with_emu_viewer() {
    let mut conn = open_in_memory().unwrap();
    assert_eq!(
        upsert_viewer_orgs(&mut conn, EMU, &["acme", "initech"]).unwrap(),
        2
    );
    let account: String = conn
        .query_row("SELECT login FROM account", [], |r| r.get(0))
        .unwrap();
    assert_eq!(account, EMU);
    let orgs: Vec<String> = list_orgs(&conn)
        .unwrap()
        .into_iter()
        .map(|o| o.login)
        .collect();
    assert_eq!(orgs, ["acme", "initech"]);
    assert!(upsert_viewer_orgs(&mut conn, EMU, &["acme_corp"]).is_err());
}
