//! U58 to U60 through the commands: a temp remote and clone, a temp database.

use super::*;
use crate::git::test_repo::{Fixture, PR_ID, PR_NUMBER, sh_git};

struct T {
    f: Fixture,
    db: Db,
}

fn setup(tag: &str) -> T {
    let f = Fixture::new(tag);
    let db = Db::open(&f.dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO account (id, login) VALUES (1, 'tom');
             INSERT INTO me (id, login) VALUES (1, 'tom');
             INSERT INTO org (id, account_id, login) VALUES (1, 1, 'example-org');",
        )?;
        c.execute(
            "INSERT INTO repo (id, org_id, name, full_name, local_path)
             VALUES (1, 1, 'example-repo', 'example-org/example-repo', ?1)",
            [f.clone.to_str().unwrap()],
        )?;
        c.execute(
            "INSERT INTO pull_request (node_id, repo_id, number, title, url, state, base_ref,
                 head_sha, created_at, remote_updated_at, summary_fetched_at)
             VALUES (?1, 1, ?2, 't', 'u', 'OPEN', 'main', ?3, 't', 't', 't')",
            rusqlite::params![PR_ID, PR_NUMBER, f.pr_head],
        )?;
        Ok(())
    })
    .unwrap();
    T { f, db }
}

impl T {
    fn open(&self) -> ReviewData {
        open_review_with(&self.db, PR_ID).unwrap()
    }
    fn view(&self, f: &ReviewFile) {
        let blob = f.new_blob.as_deref();
        self.db
            .write(|c| store::set_file_viewed(c, PR_ID, &f.path, blob, "2026-12-01T00:00:00Z"))
            .unwrap();
    }
    /// A new version of the PR's file, seen by the sync.
    fn push(&self, text: &str) -> String {
        let head = self.f.push_pr_ref(PR_NUMBER, text);
        self.db
            .write(|c| {
                c.execute("UPDATE pull_request SET head_sha = ?1", [&head])?;
                Ok(())
            })
            .unwrap();
        head
    }
}

#[test]
fn a_file_stays_viewed_until_it_changes() {
    let t = setup("rvc-viewed");
    let d = t.open();
    assert_eq!(d.head, t.f.pr_head);
    assert_eq!(d.files.len(), 1);
    assert!(!d.files[0].viewed && d.since.is_none() && !d.offline && !d.merged);
    t.view(&d.files[0]);
    assert!(t.open().files[0].viewed);
    t.push("another version");
    assert!(!t.open().files[0].viewed);
}

#[test]
fn since_my_review_counts_from_the_newer_of_mark_and_github_review() {
    let t = setup("rvc-since");
    let first = t.open().head;
    let mark = ReviewMark {
        head: first.clone(),
        at: "2026-12-02T00:00:00Z".into(),
    };
    set_reviewed_with(&t.db, PR_ID, Some(mark.clone())).unwrap();
    let s = t.open().since.unwrap();
    assert_eq!((s.files.unwrap().len(), s.on_github), (0, false));

    // A force push replaces the commit; the reviewed one is still compared.
    let second = t.push("second");
    let d = t.open();
    let s = d.since.unwrap();
    assert!(s.exact);
    assert_eq!(s.files.unwrap()[0].path, "pr7.txt");
    assert_eq!(d.mark, Some(mark));

    t.db.write(|c| {
        c.execute(
            "INSERT INTO review (id, pr_id, author_login, state, commit_sha, submitted_at)
             VALUES ('R1', ?1, 'Tom', 'COMMENTED', ?2, '2026-12-03T00:00:00Z')",
            [PR_ID, &second],
        )?;
        Ok(())
    })
    .unwrap();
    let s = t.open().since.unwrap();
    assert_eq!((s.files.unwrap().len(), s.on_github), (0, true));

    set_reviewed_with(&t.db, PR_ID, None).unwrap();
    assert_eq!(t.open().mark, None);
}

#[test]
fn a_reviewed_commit_nobody_has_any_more_is_said_so() {
    let t = setup("rvc-lost");
    t.db.write(|c| {
        c.execute(
            "INSERT INTO review (id, pr_id, author_login, state, commit_sha, submitted_at)
             VALUES ('R1', ?1, 'tom', 'APPROVED', ?2, '2026-12-03T00:00:00Z')",
            [PR_ID, &"ab".repeat(20)],
        )?;
        Ok(())
    })
    .unwrap();
    assert_eq!(t.open().since.unwrap().files, None);
}

#[test]
fn works_offline_once_fetched_and_says_when_it_is_behind() {
    let t = setup("rvc-offline");
    let away = t.f.dir.join("away.git");
    assert!(!t.open().offline);
    std::fs::rename(t.f.dir.join("remote.git"), &away).unwrap();
    assert!(!t.open().offline, "nothing to fetch, nothing missing");
    t.db.write(|c| {
        c.execute("UPDATE pull_request SET head_sha = ?1", ["cd".repeat(20)])?;
        Ok(())
    })
    .unwrap();
    assert!(t.open().offline);
    // Another base branch: the earlier fetch would show the wrong changes.
    t.db.write(|c| {
        c.execute("UPDATE pull_request SET base_ref = 'release'", [])?;
        Ok(())
    })
    .unwrap();
    assert_eq!(open_review_with(&t.db, PR_ID), Err(ReviewError::Fetch));
}

#[test]
fn a_merged_pr_and_a_missing_clone_are_told_apart() {
    let t = setup("rvc-merged");
    let seed = t.f.dir.join("seed");
    sh_git(&seed, &["push", "-q", "origin", "HEAD:main"]);
    let d = t.open();
    assert!(d.merged && d.files.is_empty());

    // With a merge commit, and work on top, its changes are still there.
    sh_git(&seed, &["checkout", "-q", "-B", "main", "HEAD~1"]);
    sh_git(&seed, &["commit", "-q", "--allow-empty", "-m", "before"]);
    sh_git(
        &seed,
        &["merge", "-q", "--no-ff", "-m", "merge", &t.f.pr_head],
    );
    sh_git(&seed, &["commit", "-q", "--allow-empty", "-m", "after"]);
    sh_git(&seed, &["push", "-q", "-f", "origin", "main"]);
    t.db.write(|c| {
        c.execute("DELETE FROM pr_review", [])?;
        Ok(())
    })
    .unwrap();
    let d = t.open();
    assert!(!d.merged);
    assert_eq!(d.files[0].path, "pr7.txt");
    t.db.write(|c| {
        c.execute("UPDATE repo SET local_path = '/nowhere/at/all'", [])?;
        Ok(())
    })
    .unwrap();
    assert_eq!(open_review_with(&t.db, PR_ID), Err(ReviewError::NotCloned));
    assert_eq!(open_review_with(&t.db, "x"), Err(ReviewError::UnknownPr));
}

#[test]
fn files_and_images_are_read_by_blob() {
    let t = setup("rvc-file");
    let f = t.open().files.remove(0);
    let d = review_file_with(&t.db, PR_ID, None, f.new_blob.as_deref(), false).unwrap();
    assert!(matches!(d, FileDiff::Text { new, .. } if new == "pr 7 change"));
    let blob = f.new_blob.unwrap();
    assert_eq!(
        review_image_with(&t.db, PR_ID, "a.PNG", &blob).unwrap(),
        ReviewImage::Data {
            url: "data:image/png;base64,cHIgNyBjaGFuZ2U=".into(),
            bytes: 11
        }
    );
    assert_eq!(
        review_image_with(&t.db, PR_ID, "a.txt", &blob),
        Err(ReviewError::Invalid)
    );
}

#[test]
fn searches_and_opens_files_the_pr_does_not_touch() {
    let t = setup("rvc-find");
    t.open();
    let names = sh_git(&t.f.clone, &["ls-tree", "-r", "--name-only", "HEAD"]);
    let other = names.lines().next().unwrap();
    let got = find_in_repo_with(&t.db, PR_ID, other, false).unwrap();
    assert!(got.files.iter().any(|f| f == other));
    assert!(matches!(
        repo_file_with(&t.db, PR_ID, other),
        Ok(RepoFile::Text(_))
    ));
    for bad in ["", "x", "a\nb"] {
        let r = find_in_repo_with(&t.db, PR_ID, bad, false);
        assert_eq!(r, Err(ReviewError::Invalid));
    }
    let r = repo_file_with(&t.db, PR_ID, "no/such.txt");
    assert_eq!(r, Err(ReviewError::Invalid));
}
