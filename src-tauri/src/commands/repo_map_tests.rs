//! U77 on a real clone: stacks, distances, folders, and that a refresh
//! leaves the clone's own branches and working tree alone.

use super::*;
use crate::git::test_repo::{Fixture, sh_git};

struct Repo {
    f: Fixture,
    db: Db,
}

impl Repo {
    fn new(tag: &str) -> Self {
        let f = Fixture::new(tag);
        let db = Db::open(&f.dir.join("map.db")).unwrap();
        let clone = f.clone.to_str().unwrap().to_string();
        db.write(|c| {
            c.execute_batch(
                "INSERT INTO account (id, login) VALUES (1, 'tom');
                 INSERT INTO me (id, login) VALUES (1, 'tom');
                 INSERT INTO org (id, account_id, login) VALUES (1, 1, 'o');",
            )?;
            c.execute(
                "INSERT INTO repo (id, org_id, name, full_name, default_branch, local_path)
                 VALUES (1, 1, 'r', 'o/r', 'main', ?1)",
                [&clone],
            )?;
            Ok(())
        })
        .unwrap();
        Repo { f, db }
    }

    fn pr(&self, n: i32, head: &str, base: &str, state: &str) {
        self.db
            .write(|c| {
                c.execute(
                    "INSERT INTO pull_request (node_id, repo_id, number, title, url, state,
                         author_login, head_ref, base_ref, created_at, remote_updated_at,
                         summary_fetched_at)
                     VALUES (?1, 1, ?2, 't', 'u', ?3, 'Tom', ?4, ?5, 't', 't', 't')",
                    params![format!("PR_{n}"), n, state, head, base],
                )?;
                Ok(())
            })
            .unwrap();
    }

    /// Commits in the seed on `branch` (made from `from`) and pushes it.
    fn push(&self, branch: &str, from: &str, to: &str) {
        let seed = self.f.dir.join("seed");
        sh_git(&seed, &["checkout", "-q", "-B", branch, from]);
        sh_git(&seed, &["commit", "-q", "--allow-empty", "-m", branch]);
        sh_git(
            &seed,
            &["push", "-q", "-f", "origin", &format!("HEAD:{to}")],
        );
    }

    fn map(&self) -> RepoMap {
        repo_map_with(&self.db, 1).unwrap()
    }
}

fn find<'a>(m: &'a RepoMap, id: &str) -> &'a MapBranch {
    m.branches
        .iter()
        .find(|b| b.id == id)
        .unwrap_or_else(|| panic!("no {id} in {:?}", m.branches))
}

fn counts(b: &MapBranch) -> (Option<u32>, Option<u32>, Option<u32>) {
    (b.ahead, b.behind, b.steps_back)
}

#[test]
fn a_stack_is_measured_from_what_it_builds_on_once_fetched() {
    let r = Repo::new("map-stack");
    r.push("a", "main", "refs/pull/11/head");
    r.push("b", "a", "refs/pull/12/head");
    r.push("a", "a", "refs/pull/11/head");
    r.push("main", "main", "refs/heads/main");
    r.pr(11, "a", "main", "OPEN");
    r.pr(12, "b", "a", "OPEN");
    // Not fetched yet: the shape is known, the distances are not.
    let m = r.map();
    assert_eq!(find(&m, "pr:12").parent.as_deref(), Some("pr:11"));
    assert_eq!(counts(find(&m, "pr:12")), (None, None, None));
    assert!(m.cloned && m.fetched_at.is_none());

    let before = r.f.clone_state();
    let origin = sh_git(&r.f.clone, &["rev-parse", "origin/main"]);
    let m = refresh_repo_map_with(&r.db, 1, "2026-12-24T10:00:00Z").unwrap();
    assert_eq!(m.fetched_at.as_deref(), Some("2026-12-24T10:00:00Z"));
    assert_eq!(counts(find(&m, "pr:11")), (Some(2), Some(1), Some(1)));
    // #11 went on by one commit since #12 was built on it.
    assert_eq!(counts(find(&m, "pr:12")), (Some(1), Some(1), None));
    assert!(find(&m, "pr:11").pr.as_ref().unwrap().mine);
    assert_eq!(r.f.clone_state(), before);
    assert_eq!(sh_git(&r.f.clone, &["rev-parse", "origin/main"]), origin);
    assert_eq!(
        sh_git(&r.f.clone, &["branch", "--format=%(refname)"]),
        "refs/heads/main"
    );
}

#[test]
fn a_closed_pr_s_fetched_head_is_forgotten() {
    let r = Repo::new("map-prune");
    r.push("a", "main", "refs/pull/11/head");
    r.pr(11, "a", "main", "OPEN");
    refresh_repo_map_with(&r.db, 1, "t").unwrap();
    let refs = || {
        sh_git(
            &r.f.clone,
            &["for-each-ref", "--format=%(refname)", "refs/octoloco/"],
        )
    };
    assert!(refs().contains("map/pr/11"));
    r.db.write(|c| {
        c.execute("UPDATE pull_request SET state = 'MERGED'", [])?;
        Ok(())
    })
    .unwrap();
    refresh_repo_map_with(&r.db, 1, "t").unwrap();
    assert_eq!(refs(), "refs/octoloco/map/main");
}

#[test]
fn branches_of_the_clone_show_with_their_folder_unless_they_are_in_main() {
    let r = Repo::new("map-local");
    r.pr(7, "side-7", "main", "OPEN");
    r.pr(5, "old-try", "main", "MERGED");
    let c = &r.f.clone;
    sh_git(c, &["branch", "nothing-new"]);
    let tree = |name: &str| r.f.dir.join(name).to_str().unwrap().to_string();
    sh_git(c, &["worktree", "add", "-q", "-b", "old-try", &tree("w1")]);
    sh_git(
        &r.f.dir.join("w1"),
        &["commit", "-q", "--allow-empty", "-m", "x"],
    );
    sh_git(
        c,
        &["worktree", "add", "-q", "-b", "octoloco/pr-7", &tree("w2")],
    );
    let m = r.map();
    assert_eq!(m.in_main, 1);
    let ids: Vec<_> = m.branches.iter().map(|b| b.id.as_str()).collect();
    assert_eq!(ids, ["pr:7", "local:old-try"]);
    let old = find(&m, "local:old-try");
    assert_eq!(counts(old), (Some(1), Some(0), Some(0)));
    assert!(
        old.old_pr
            .as_ref()
            .is_some_and(|p| p.merged && p.number == 5)
    );
    assert!(old.folder.as_deref().unwrap().ends_with("w1") && !old.in_clone);
    assert!(find(&m, "pr:7").folder.as_deref().unwrap().ends_with("w2"));
}

#[test]
fn an_uncloned_repo_shows_the_shape_and_odd_bases_and_circles_do_no_harm() {
    let r = Repo::new("map-shape");
    r.db.write(|c| {
        c.execute("UPDATE repo SET local_path = NULL", [])?;
        Ok(())
    })
    .unwrap();
    r.pr(1, "x", "release/2", "OPEN");
    r.pr(2, "p", "q", "OPEN");
    r.pr(3, "q", "p", "OPEN");
    // A fork's PR from its own main: #5 does not build on it.
    r.pr(4, "main", "main", "OPEN");
    r.pr(5, "z", "main", "OPEN");
    let m = r.map();
    assert!(!m.cloned);
    assert_eq!(find(&m, "pr:1").parent.as_deref(), Some("base:release/2"));
    assert!(find(&m, "base:release/2").base_only);
    for id in ["pr:2", "pr:3", "pr:5"] {
        assert_eq!(find(&m, id).parent, None);
    }
    assert_eq!(
        refresh_repo_map_with(&r.db, 1, "t"),
        Err(MapError::NotCloned)
    );
    assert_eq!(repo_map_with(&r.db, 9), Err(MapError::UnknownRepo));
}
