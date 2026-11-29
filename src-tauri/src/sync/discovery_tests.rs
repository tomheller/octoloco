//! S16: the discovery query excludes ignored repos with `-repo:` qualifiers.

use super::discovery::discovery_query;
use crate::gh::discovery::SearchKind;

#[test]
fn ignored_repo_adds_repo_qualifier() {
    for kind in SearchKind::ALL {
        let q = discovery_query("acme", kind, &["x/y".to_string()]).unwrap();
        assert!(q.contains("-repo:x/y"), "{q}");
        assert!(q.contains("org:acme"), "{q}");
    }
}

#[test]
fn empty_ignore_list_has_no_repo_qualifier() {
    for kind in SearchKind::ALL {
        let q = discovery_query("acme", kind, &[]).unwrap();
        assert!(!q.contains("-repo"), "{q}");
    }
}

#[test]
fn hostile_repo_name_is_refused() {
    assert!(discovery_query("acme", SearchKind::Author, &["x/y org:z".to_string()]).is_err());
}
