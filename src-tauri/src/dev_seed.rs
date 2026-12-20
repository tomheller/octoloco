//! A realistic local database for development, so the real app (real Rust
//! commands, real SQLite) can be run without GitHub: `pnpm dev:seed`.
//!
//! The viewer is `tom`. The PRs are chosen so every common inbox reason
//! shows up, with sizes, CI states, labels, a bot author, a lockfile-heavy
//! PR, a pinned PR, a finished one and an old one. Times are relative to now,
//! so "waiting 2 days" stays true. Local only: nothing here talks to GitHub.

use std::path::Path;

use chrono::{Duration, Utc};

use crate::db::detail::{DetailBatch, EventRow, PrDetail, ReviewRow};
use crate::db::discovery::{DiscoveryBatch, LabelRow, ParticipantRow, PrRow, RepoRow, UserRole};
use crate::db::pr_files::PrFileRow;
use crate::db::{Db, DbResult};
use crate::inbox::store::recompute_hook;

/// The viewer of the seeded inbox.
pub const VIEWER: &str = "tom";

fn ago(hours: i64) -> String {
    (Utc::now() - Duration::hours(hours))
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

/// One PR to seed.
struct Spec {
    repo: &'static str,
    number: i64,
    title: &'static str,
    author: &'static str,
    /// Hours since the PR last moved.
    updated: i64,
    additions: i64,
    deletions: i64,
    files: i64,
    ci: &'static str,
    decision: Option<&'static str>,
    mergeable: Option<&'static str>,
    merge_state: Option<&'static str>,
    draft: bool,
    /// I was asked to review (by name).
    asked: bool,
    /// Review requested of someone else.
    others_asked: bool,
    /// I reviewed an older commit, so new commits or a re-request apply.
    reviewed_before: bool,
    /// A commit was pushed after my review.
    pushed_since: bool,
    labels: &'static [&'static str],
}

const fn spec(repo: &'static str, number: i64, title: &'static str, author: &'static str) -> Spec {
    Spec {
        repo,
        number,
        title,
        author,
        updated: 6,
        additions: 40,
        deletions: 10,
        files: 3,
        ci: "SUCCESS",
        decision: None,
        mergeable: Some("MERGEABLE"),
        merge_state: None,
        draft: false,
        asked: false,
        others_asked: false,
        reviewed_before: false,
        pushed_since: false,
        labels: &[],
    }
}

fn specs() -> Vec<Spec> {
    vec![
        Spec {
            updated: 3,
            additions: 412,
            deletions: 38,
            files: 9,
            asked: true,
            labels: &["billing", "frontend"],
            ..spec("acme/web", 412, "Add usage-based billing page", "priya-r")
        },
        Spec {
            updated: 5,
            additions: 120,
            deletions: 40,
            files: 5,
            ci: "PENDING",
            asked: true,
            reviewed_before: true,
            labels: &["backend"],
            ..spec(
                "acme/api",
                87,
                "Retry webhook deliveries with backoff",
                "marcus-b",
            )
        },
        Spec {
            updated: 9,
            additions: 260,
            deletions: 175,
            files: 12,
            reviewed_before: true,
            pushed_since: true,
            ..spec(
                "acme/api",
                1290,
                "Migrate session store to Redis streams",
                "jlindqvist",
            )
        },
        Spec {
            updated: 26,
            additions: 4,
            deletions: 4,
            files: 2,
            asked: true,
            labels: &["dependencies"],
            ..spec(
                "lumen/sdk",
                31,
                "Bump tokio from 1.51 to 1.54",
                "dependabot[bot]",
            )
        },
        Spec {
            updated: 40,
            additions: 2140,
            deletions: 310,
            files: 3,
            asked: true,
            labels: &["refactor"],
            ..spec(
                "acme/web",
                733,
                "Move the settings screens to the new layout",
                "sofia-m",
            )
        },
        Spec {
            updated: 55,
            additions: 18,
            deletions: 3,
            files: 1,
            asked: true,
            ..spec(
                "lumen/docs",
                58,
                "Fix the broken link in the install guide",
                "ben-k",
            )
        },
        Spec {
            updated: 30,
            additions: 88,
            deletions: 61,
            files: 6,
            decision: Some("CHANGES_REQUESTED"),
            ..spec("acme/web", 655, "Rework the onboarding checklist", "tom")
        },
        Spec {
            updated: 52,
            additions: 33,
            deletions: 9,
            files: 3,
            ci: "FAILURE",
            ..spec("acme/api", 640, "Cache the org chart query", "tom")
        },
        Spec {
            updated: 96,
            additions: 120,
            deletions: 2,
            files: 4,
            mergeable: Some("CONFLICTING"),
            ..spec("lumen/docs", 44, "Document the release process", "tom")
        },
        Spec {
            updated: 120,
            additions: 6,
            deletions: 6,
            files: 1,
            decision: Some("APPROVED"),
            merge_state: Some("CLEAN"),
            ..spec("acme/api", 639, "Fix off-by-one in pagination", "tom")
        },
        Spec {
            updated: 20,
            others_asked: true,
            ..spec("acme/api", 201, "Split the invoice export job", "tom")
        },
        Spec {
            updated: 70,
            additions: 300,
            deletions: 0,
            files: 5,
            draft: true,
            ..spec("acme/web", 202, "Spike: offline mode for the editor", "tom")
        },
        Spec {
            updated: 24 * 30,
            additions: 14,
            deletions: 2,
            files: 1,
            asked: true,
            ..spec(
                "lumen/sdk",
                9,
                "Handle empty responses in the client",
                "old-timer",
            )
        },
    ]
}

fn pr_id(s: &Spec) -> String {
    format!("PR_seed_{}_{}", s.repo.replace('/', "_"), s.number)
}

fn pr_row(s: &Spec, repo_node: &str) -> PrRow {
    let mut participants = vec![ParticipantRow::User {
        login: s.author.to_string(),
        role: UserRole::Author,
    }];
    if s.asked {
        participants.push(ParticipantRow::User {
            login: VIEWER.into(),
            role: UserRole::ReviewRequested,
        });
    }
    if s.others_asked {
        participants.push(ParticipantRow::User {
            login: "sofia-m".into(),
            role: UserRole::ReviewRequested,
        });
    }
    PrRow {
        node_id: pr_id(s),
        repo_node_id: repo_node.to_string(),
        number: s.number,
        title: s.title.to_string(),
        body: Some(format!("{}\n\nSeeded for local development.", s.title)),
        url: format!("https://github.com/{}/pull/{}", s.repo, s.number),
        author_login: Some(s.author.to_string()),
        state: "OPEN".into(),
        is_draft: s.draft,
        head_ref: Some(format!("feature/{}", s.number)),
        head_sha: Some(format!("a{:039x}", s.number)),
        base_ref: Some("main".into()),
        review_decision: s.decision.map(str::to_string),
        mergeable: s.mergeable.map(str::to_string),
        merge_state_status: s.merge_state.map(str::to_string),
        ci_state: Some(s.ci.to_string()),
        additions: Some(s.additions),
        deletions: Some(s.deletions),
        changed_files: Some(s.files),
        created_at: ago(s.updated + 48),
        remote_updated_at: ago(s.updated),
        closed_at: None,
        merged_at: None,
        participants,
        labels: s
            .labels
            .iter()
            .map(|l| LabelRow {
                name: (*l).to_string(),
                color: None,
            })
            .collect(),
    }
}

/// Writes the seeded dataset into the database in `dir` (created when
/// missing). Run it on a fresh directory: it adds an account, repos and PRs.
pub fn seed_dir(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(dir)?;
    let db = Db::open_in_dir(dir)?;
    seed(&db)?;
    Ok(())
}

/// Writes the seeded dataset through `db`.
pub fn seed(db: &Db) -> DbResult<()> {
    db.write(|c| {
        c.execute("INSERT INTO account (id, login) VALUES (1, ?1)", [VIEWER])?;
        c.execute(
            "INSERT INTO org (id, account_id, login, enabled) VALUES (1, 1, 'acme', 1), (2, 1, 'lumen', 1)",
            [],
        )?;
        Ok(())
    })?;
    let all = specs();
    for (org_id, org) in [(1_i64, "acme"), (2, "lumen")] {
        let mine: Vec<&Spec> = all.iter().filter(|s| s.repo.starts_with(org)).collect();
        let mut repos: Vec<&str> = mine.iter().map(|s| s.repo).collect();
        repos.sort_unstable();
        repos.dedup();
        let repo_rows: Vec<RepoRow> = repos
            .iter()
            .map(|full| RepoRow {
                node_id: format!("R_seed_{}", full.replace('/', "_")),
                name: full.split('/').nth(1).unwrap_or(full).to_string(),
                full_name: (*full).to_string(),
                default_branch: Some("main".into()),
                is_archived: false,
            })
            .collect();
        let prs = mine
            .iter()
            .map(|s| pr_row(s, &format!("R_seed_{}", s.repo.replace('/', "_"))))
            .collect();
        db.upsert_discovery(
            org_id,
            &DiscoveryBatch {
                repos: repo_rows,
                prs,
            },
        )?;
    }
    // Detail: my earlier reviews and pushes after them, which is what makes a
    // PR "re-review requested" or "new commits since my review".
    let details: Vec<PrDetail> = all
        .iter()
        .filter(|s| s.reviewed_before)
        .map(|s| PrDetail {
            pr_node_id: pr_id(s),
            reviews: vec![ReviewRow {
                id: format!("rev_{}", s.number),
                author_login: Some(VIEWER.into()),
                state: "COMMENTED".into(),
                commit_sha: Some(format!("b{:039x}", s.number)),
                submitted_at: Some(ago(s.updated + 30)),
            }],
            events: if s.pushed_since {
                vec![EventRow {
                    id: format!("push_{}", s.number),
                    kind: "COMMIT_PUSHED".into(),
                    actor_login: Some(s.author.to_string()),
                    actor_is_bot: false,
                    occurred_at: ago(s.updated + 2),
                    head_sha: Some(format!("a{:039x}", s.number)),
                    payload: None,
                }]
            } else {
                Vec::new()
            },
            ..PrDetail::default()
        })
        .collect();
    db.store_detail_then(&DetailBatch { prs: details }, recompute_hook)?;
    // Changed files for two PRs: a lockfile-heavy one, and a small one.
    db.store_pr_files(
        &format!("PR_seed_acme_web_{}", 733),
        &[
            file("pnpm-lock.yaml", 1500, 200, "modified"),
            file("src/settings/Layout.svelte", 380, 60, "modified"),
            file("src/settings/Sidebar.svelte", 260, 50, "added"),
        ],
    )?;
    db.write(|c| {
        // Derive everything once more now that detail and files are in.
        let ids: Vec<String> = c
            .prepare("SELECT node_id FROM pull_request")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        crate::inbox::recompute_derived(c, &ids, VIEWER, &ago(0))?;
        // One pinned PR, one already done.
        c.execute(
            "INSERT INTO pr_local_state (pr_id, pinned) VALUES (?1, 1)",
            [pr_id_of("acme/web", 412)],
        )?;
        c.execute(
            "INSERT INTO pr_local_state (pr_id, disposition, done_at, handled_until)
             VALUES (?1, 'DONE', ?2, ?2)",
            rusqlite::params![pr_id_of("lumen/docs", 58), ago(1)],
        )?;
        Ok(())
    })
}

fn file(path: &str, additions: u32, deletions: u32, status: &str) -> PrFileRow {
    PrFileRow {
        path: path.into(),
        additions,
        deletions,
        status: status.into(),
    }
}

fn pr_id_of(repo: &str, number: i64) -> String {
    format!("PR_seed_{}_{}", repo.replace('/', "_"), number)
}

#[cfg(test)]
#[path = "dev_seed_tests.rs"]
mod dev_seed_tests;
