//! #85 (W3): clone roots are scanned, `git remote -v` is matched to
//! `repo.full_name`, and `repo.local_path` is set. Runs real git on temp
//! repositories.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::*;
use crate::db::open_in_memory;

fn env() -> Vec<(OsString, OsString)> {
    [
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v.into()))
    .collect()
}

fn git(dir: &Path, args: &[&str]) {
    let st = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .envs(env())
        .output()
        .unwrap();
    assert!(
        st.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&st.stderr)
    );
}

/// A git repo at `dir` with the given remotes (name, url).
fn repo(dir: &Path, remotes: &[(&str, &str)]) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q"]);
    for (name, url) in remotes {
        git(dir, &["remote", "add", name, url]);
    }
    crate::platform::plain_path(dir.canonicalize().unwrap())
}

struct Tmp(PathBuf);
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn tmp(tag: &str) -> Tmp {
    let p = std::env::temp_dir().join(format!("octoloco-i85-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    Tmp(crate::platform::plain_path(p.canonicalize().unwrap()))
}

/// A migrated DB with repos `acme/widget`, `acme/gadget`, `Other/Thing`.
fn db_with_repos() -> Connection {
    let c = open_in_memory().unwrap();
    c.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'me');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme'), (2, 1, 'Other');
         INSERT INTO repo (id, org_id, name, full_name) VALUES
           (1, 1, 'widget', 'acme/widget'),
           (2, 1, 'gadget', 'acme/gadget'),
           (3, 2, 'Thing', 'Other/Thing');",
    )
    .unwrap();
    c
}

fn local_path(c: &Connection, id: i64) -> Option<String> {
    c.query_row("SELECT local_path FROM repo WHERE id = ?1", [id], |r| {
        r.get(0)
    })
    .unwrap()
}

fn add_root(c: &Connection, p: &Path) {
    c.execute(
        "INSERT INTO clone_root (path) VALUES (?1)",
        [p.to_str().unwrap()],
    )
    .unwrap();
}

// --- clause 1: remote URLs are parsed and matched to full_name ---

#[test]
fn w3_parses_every_github_remote_form() {
    for url in [
        "https://github.com/acme/widget.git",
        "https://github.com/acme/widget",
        "https://github.com/acme/widget/",
        "http://github.com/acme/widget.git",
        "https://user:tok@github.com/acme/widget.git",
        "git@github.com:acme/widget.git",
        "git@github.com:acme/widget",
        "git@GitHub.com:Acme/Widget.git",
        "ssh://git@github.com/acme/widget.git",
        "ssh://git@github.com:22/acme/widget.git",
        "git://github.com/acme/widget.git",
    ] {
        assert_eq!(
            parse_remote_url(url).as_deref(),
            Some("acme/widget"),
            "{url}"
        );
    }
    assert_eq!(
        parse_remote_url("git@github.com:my-org/my.repo_1.git").as_deref(),
        Some("my-org/my.repo_1")
    );
}

#[test]
fn w3_unparseable_or_foreign_remotes_yield_nothing() {
    for url in [
        "",
        "not a url",
        "/srv/git/widget.git",
        "../widget",
        "file:///srv/acme/widget.git",
        "https://gitlab.com/acme/widget.git",
        "git@gitlab.com:acme/widget.git",
        "https://github.com.evil.example/acme/widget.git",
        "https://evil.example/github.com/acme/widget.git",
        "https://github.com/acme",
        "https://github.com/acme/widget/tree/main",
        "https://github.com/acme/../widget",
        "https://github.com//widget",
        "git@github.com:acme/wid get.git",
    ] {
        assert_eq!(parse_remote_url(url), None, "{url:?}");
    }
}

#[test]
fn w3_parse_remote_v_dedups_fetch_and_push_and_skips_bad_lines() {
    let out = "origin\thttps://github.com/acme/widget.git (fetch)\n\
               origin\thttps://github.com/acme/widget.git (push)\n\
               fork\tgit@github.com:me/widget.git (fetch)\n\
               junk\n\
               local\t/srv/x.git (fetch)\n\
               \n";
    assert_eq!(parse_remote_v(out), ["acme/widget", "me/widget"]);
}

// --- clauses 1 + 2: a scan of real clones sets repo.local_path ---

#[test]
fn w3_scan_matches_clones_and_sets_local_path() {
    let t = tmp("match");
    let root = t.0.join("code");
    let widget = repo(
        &root.join("widget"),
        &[("origin", "git@github.com:acme/widget.git")],
    );
    // Nested one level (root/<org>/<repo>), with an upstream remote.
    let thing = repo(
        &root.join("other").join("thing"),
        &[
            ("origin", "https://github.com/me/thing-fork.git"),
            ("upstream", "https://github.com/other/thing"),
        ],
    );
    let c = db_with_repos();
    add_root(&c, &root);

    let report = scan_clone_roots_env(&c, &env()).unwrap();
    assert_eq!(report.clones, 2);
    assert_eq!(report.updated, 2);
    assert_eq!(report.found["acme/widget"], std::slice::from_ref(&widget));
    assert_eq!(local_path(&c, 1).as_deref(), widget.to_str());
    assert_eq!(
        local_path(&c, 3).as_deref(),
        thing.to_str(),
        "case-insensitive full_name match"
    );
    assert_eq!(local_path(&c, 2), None, "acme/gadget has no clone");

    // A rescan changes nothing.
    assert_eq!(scan_clone_roots_env(&c, &env()).unwrap().updated, 0);
    assert_eq!(local_path(&c, 1).as_deref(), widget.to_str());
}

#[test]
fn w3_existing_local_path_is_kept_and_a_moved_clone_is_followed() {
    let t = tmp("keep");
    let root = t.0.join("code");
    let a = repo(
        &root.join("a-widget"),
        &[("origin", "https://github.com/acme/widget")],
    );
    let b = repo(
        &root.join("b-widget"),
        &[("origin", "https://github.com/acme/widget")],
    );
    let c = db_with_repos();
    add_root(&c, &root);
    c.execute(
        "UPDATE repo SET local_path = ?1 WHERE id = 1",
        [b.to_str().unwrap()],
    )
    .unwrap();
    scan_clone_roots_env(&c, &env()).unwrap();
    assert_eq!(
        local_path(&c, 1).as_deref(),
        b.to_str(),
        "still a clone: kept"
    );

    std::fs::remove_dir_all(&b).unwrap();
    assert_eq!(scan_clone_roots_env(&c, &env()).unwrap().updated, 1);
    assert_eq!(local_path(&c, 1).as_deref(), a.to_str());
}

// --- clause 3: non-git directories and unparseable remotes are skipped ---

#[test]
fn w3_non_git_dirs_and_unparseable_remotes_are_skipped_without_error() {
    let t = tmp("skip");
    let root = t.0.join("code");
    std::fs::create_dir_all(root.join("notes/deeper/still")).unwrap();
    std::fs::write(root.join("README.txt"), "a file, not a dir").unwrap();
    repo(&root.join("no-remote"), &[]);
    repo(
        &root.join("local-remote"),
        &[("origin", "/srv/git/widget.git")],
    );
    repo(
        &root.join("gitlab"),
        &[("origin", "git@gitlab.com:acme/widget.git")],
    );
    repo(&root.join("odd"), &[("origin", "::not a url::")]);
    // A `.git` that is not a repository makes git fail: skipped.
    std::fs::create_dir_all(root.join("broken")).unwrap();
    std::fs::write(root.join("broken/.git"), "gitdir: /nowhere\n").unwrap();
    // A clone too deep to be scanned.
    repo(
        &root.join("a/b/widget"),
        &[("origin", "https://github.com/acme/widget")],
    );
    let good = repo(
        &root.join("gadget"),
        &[("origin", "https://github.com/acme/gadget")],
    );

    let c = db_with_repos();
    add_root(&c, &root);
    add_root(&c, &t.0.join("does-not-exist"));
    add_root(&c, &root.join("README.txt"));

    let report = scan_clone_roots_env(&c, &env()).unwrap();
    assert_eq!(report.found.keys().collect::<Vec<_>>(), ["acme/gadget"]);
    // A GitLab remote naming a repo the app lists is accepted on the path alone.
    assert_eq!(report.loose.keys().collect::<Vec<_>>(), ["acme/widget"]);
    assert_eq!(report.updated, 2);
    assert_eq!(local_path(&c, 2).as_deref(), good.to_str());
    assert!(local_path(&c, 1).is_some_and(|p| p.ends_with("gitlab")));
    assert_eq!(local_path(&c, 3), None);
}

#[test]
fn w3_a_root_that_is_itself_a_clone_is_matched() {
    let t = tmp("self");
    let clone = repo(
        &t.0.join("widget"),
        &[("origin", "https://github.com/acme/widget.git")],
    );
    let c = db_with_repos();
    add_root(&c, &clone);
    scan_clone_roots_env(&c, &env()).unwrap();
    assert_eq!(local_path(&c, 1).as_deref(), clone.to_str());
}

#[test]
fn w3_no_roots_is_an_empty_scan() {
    let c = db_with_repos();
    assert_eq!(
        scan_clone_roots_env(&c, &env()).unwrap(),
        ScanReport::default()
    );
    assert_eq!(clone_roots(&c).unwrap(), Vec::<PathBuf>::new());
}

// --- W3: a clone is found when a git config rewrite hides github.com, and by its key alias host ---

#[test]
fn w3_ssh_host_aliases_are_read_as_github() {
    for url in [
        "git@github-work:acme/widget.git",
        "git@github_work:acme/widget.git",
        "git@github.com-work:acme/widget.git",
        "ssh://git@ssh.github.com:443/acme/widget.git",
    ] {
        assert_eq!(
            parse_remote_url(url).as_deref(),
            Some("acme/widget"),
            "{url}"
        );
    }
    for url in [
        "git@githubby.example:acme/widget.git",
        "git@mygithub.com:acme/widget.git",
        "git@github.example.com:acme/widget.git",
    ] {
        assert_eq!(parse_remote_url(url), None, "{url}");
    }
}

#[test]
fn w3_an_insteadof_rewrite_to_a_host_alias_does_not_hide_the_clone() {
    let t = tmp("rewrite");
    let root = t.0.join("code");
    // The config says github.com; the user's rewrite makes `git remote -v`
    // print an alias that names another key.
    let dir = repo(
        &root.join("acme/widget"),
        &[("origin", "git@github.com:acme/widget.git")],
    );
    git(
        &dir,
        &[
            "config",
            "url.git@my-key-host:.insteadOf",
            "git@github.com:",
        ],
    );
    let shown = remote_v(&dir, &env()).unwrap();
    assert!(shown.contains("git@my-key-host:acme/widget.git"), "{shown}");
    let c = db_with_repos();
    add_root(&c, &root);
    let report = scan_clone_roots_env(&c, &env()).unwrap();
    assert_eq!(report.found.keys().collect::<Vec<_>>(), ["acme/widget"]);
    assert_eq!(report.found["acme/widget"], [dir]);
}

// --- W3: the account part of a remote may be anything, `@` included ---

#[test]
fn w3_any_user_in_front_of_the_host_is_read() {
    for url in [
        "tom@example.com@github.com:acme/widget.git",
        "org-1234@github.com:acme/widget.git",
        "github.com:acme/widget.git",
        "https://tom@example.com@github.com/acme/widget.git",
        "https://tom%40example.com:tok@github.com/acme/widget.git",
        "https://tom@example.com:tok@github.com/acme/widget.git",
        "ssh://tom@example.com@github.com/acme/widget.git",
        "tom@example.com@github-work:acme/widget.git",
    ] {
        assert_eq!(
            parse_remote_url(url).as_deref(),
            Some("acme/widget"),
            "{url}"
        );
    }
    for url in [
        "tom@example.com:acme/widget.git",
        "tom@github.com.evil.example:acme/widget.git",
        "C:\\code\\widget",
        "/home/tom@example.com/code/widget",
    ] {
        assert_eq!(parse_remote_url(url), None, "{url}");
    }
}

#[test]
fn w3_a_clone_under_a_home_with_an_at_sign_is_found() {
    let t = tmp("at@home");
    let root = t.0.join("me@example.com/projects");
    let dir = repo(
        &root.join("widget"),
        &[("origin", "me@example.com@github.com:acme/widget.git")],
    );
    let c = db_with_repos();
    add_root(&c, &root);
    let report = scan_clone_roots_env(&c, &env()).unwrap();
    assert_eq!(report.found["acme/widget"], [dir]);
    assert_eq!(report.updated, 1);
}

// --- W3: any host is accepted when the path names a repo the app lists ---

#[test]
fn w3_any_host_reads_the_path_only() {
    for url in [
        "git@work-key:acme/widget.git",
        "me@example.com@gh-personal:acme/widget.git",
        "ssh://git@git.example.com:2222/acme/widget.git",
        "https://gitlab.com/acme/widget",
        "git@gitlab.com:acme/widget.git",
    ] {
        assert_eq!(
            parse_remote_url_any_host(url).as_deref(),
            Some("acme/widget"),
            "{url}"
        );
        assert_eq!(
            parse_remote_url(url).is_some(),
            url.contains("github"),
            "{url}"
        );
    }
    for url in [
        "",
        "/srv/git/widget.git",
        "../widget",
        "C:\\code\\acme\\widget",
        "file:///srv/acme/widget.git",
        "git@host:acme",
        "git@host:acme/widget/tree/main",
        "git@host:../widget",
    ] {
        assert_eq!(parse_remote_url_any_host(url), None, "{url}");
    }
}

#[test]
fn w3_a_clone_with_an_unrecognisable_key_alias_host_still_matches_a_listed_repo() {
    let t = tmp("alias");
    let root = t.0.join("code");
    let dir = repo(
        &root.join("widget"),
        &[("origin", "git@work-key:acme/widget.git")],
    );
    let unlisted = repo(
        &root.join("mystery"),
        &[("origin", "git@work-key:nobody/mystery.git")],
    );
    let c = db_with_repos();
    add_root(&c, &root);
    let report = scan_clone_roots_env(&c, &env()).unwrap();
    assert!(report.found.is_empty(), "no GitHub remote was named");
    assert_eq!(report.loose["acme/widget"], std::slice::from_ref(&dir));
    assert_eq!(report.updated, 1, "only the repo the app lists is recorded");
    let stored: Option<String> = c
        .query_row(
            "SELECT local_path FROM repo WHERE full_name = 'acme/widget'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored.as_deref(), dir.to_str());
    assert!(unlisted.exists());
}
