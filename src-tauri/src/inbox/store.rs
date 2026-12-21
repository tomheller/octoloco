//! Loads derive's inputs from the db and writes `pr_derived` (I1, S14).
//!
//! [`recompute_derived`] recomputes `pr_derived` for given PR ids on a
//! connection the caller already holds a transaction on; it opens no
//! transaction of its own and never commits. [`recompute_hook`] has the
//! exact shape `sync::detail::sync_details` / `db::detail::store_detail_then`
//! take as their after-hook. Nothing here reads or writes `pr_local_state`.

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::derive::{Check, Event, Me, Participant, Pr, Review, Thread, ThreadComment, derive};
use crate::db::{DbError, DbResult};
use crate::settings;

/// Everything derive reads for one PR.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PrInputs {
    pub pr: Pr,
    pub participants: Vec<Participant>,
    pub reviews: Vec<Review>,
    pub threads: Vec<Thread>,
    pub checks: Vec<Check>,
    pub events: Vec<Event>,
}

/// The viewer for `me`: my teams (`my_team`) and the stale/muted settings.
/// Refuses a blank `me`.
pub fn load_me(conn: &Connection, me: &str) -> DbResult<Me> {
    if me.trim().is_empty() {
        return Err(DbError::MissingMe);
    }
    // This account's teams, plus any stored before teams were per account.
    let teams = conn
        .prepare(
            "SELECT org_login || '/' || team_slug FROM my_team
             WHERE account_login = '' OR lower(account_login) = lower(?1) ORDER BY 1",
        )?
        .query_map([me.trim()], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let s = settings::load(conn)?;
    Ok(Me {
        login: me.trim().to_string(),
        teams,
        muted_bots: s.muted_bots,
        stale_days: s.stale_days,
    })
}

/// Reads one PR's inputs; `None` when the PR is not stored.
pub fn load_inputs(conn: &Connection, pr_id: &str) -> DbResult<Option<PrInputs>> {
    let pr = conn
        .query_row(
            "SELECT author_login, state, is_draft, head_sha, review_decision, mergeable,
                    merge_state_status, ci_state, created_at, remote_updated_at
             FROM pull_request WHERE node_id = ?1",
            [pr_id],
            |r| {
                Ok(Pr {
                    author_login: r.get(0)?,
                    state: r.get(1)?,
                    is_draft: r.get(2)?,
                    head_sha: r.get(3)?,
                    review_decision: r.get(4)?,
                    mergeable: r.get(5)?,
                    merge_state_status: r.get(6)?,
                    ci_state: r.get(7)?,
                    created_at: r.get(8)?,
                    remote_updated_at: r.get(9)?,
                })
            },
        )
        .optional()?;
    let Some(pr) = pr else { return Ok(None) };
    let participants = conn
        .prepare(
            "SELECT login, role, is_team FROM pr_participant WHERE pr_id = ?1
             ORDER BY login, role",
        )?
        .query_map([pr_id], |r| {
            Ok(Participant {
                login: r.get(0)?,
                role: r.get(1)?,
                is_team: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let reviews = conn
        .prepare(
            "SELECT author_login, state, commit_sha, submitted_at FROM review
             WHERE pr_id = ?1 ORDER BY id",
        )?
        .query_map([pr_id], |r| {
            Ok(Review {
                author_login: r.get(0)?,
                state: r.get(1)?,
                commit_sha: r.get(2)?,
                submitted_at: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let thread_rows = conn
        .prepare(
            "SELECT id, root_author_login, is_resolved FROM review_thread
             WHERE pr_id = ?1 ORDER BY id",
        )?
        .query_map([pr_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut comments_of = conn.prepare(
        "SELECT author_login, created_at FROM comment WHERE thread_id = ?1
         ORDER BY created_at, id",
    )?;
    let mut threads = Vec::with_capacity(thread_rows.len());
    for (id, root, resolved) in thread_rows {
        let comments = comments_of
            .query_map([&id], |r| {
                Ok(ThreadComment {
                    author_login: r.get(0)?,
                    created_at: r.get(1)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        threads.push(Thread {
            root_author_login: root,
            is_resolved: resolved,
            comments,
        });
    }
    let checks = conn
        .prepare("SELECT head_sha, status, conclusion FROM check_run WHERE pr_id = ?1 ORDER BY id")?
        .query_map([pr_id], |r| {
            Ok(Check {
                head_sha: r.get(0)?,
                status: r.get(1)?,
                conclusion: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let events = conn
        .prepare(
            "SELECT kind, actor_login, actor_is_bot, occurred_at FROM pr_event
             WHERE pr_id = ?1 ORDER BY occurred_at, id",
        )?
        .query_map([pr_id], |r| {
            Ok(Event {
                kind: r.get(0)?,
                actor_login: r.get(1)?,
                actor_is_bot: r.get(2)?,
                occurred_at: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(PrInputs {
        pr,
        participants,
        reviews,
        threads,
        checks,
        events,
    }))
}

/// Recomputes `pr_derived` for `pr_ids` as seen by `me` at `now`, on the
/// caller's connection (normally inside the caller's transaction, which
/// this never commits or rolls back). Ids that are not stored are skipped.
/// Returns how many rows were written.
pub fn recompute_derived(
    conn: &Connection,
    pr_ids: &[String],
    me: &str,
    now: &str,
) -> DbResult<usize> {
    // Each PR is judged as its owning account when that account is an enabled
    // extra, else as `me`; one Me per distinct login.
    let mut viewers: std::collections::HashMap<String, Me> = std::collections::HashMap::new();
    let mut upsert = conn.prepare(
        "INSERT INTO pr_derived
           (pr_id, my_role, bucket, reason, reasons_json, urgency, is_stale, computed_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(pr_id) DO UPDATE SET
           my_role = excluded.my_role, bucket = excluded.bucket, reason = excluded.reason,
           reasons_json = excluded.reasons_json, urgency = excluded.urgency,
           is_stale = excluded.is_stale, computed_at = excluded.computed_at",
    )?;
    let mut written = 0;
    for id in pr_ids {
        let Some(i) = load_inputs(conn, id)? else {
            continue;
        };
        let login = owner_login(conn, id)?.unwrap_or_else(|| me.to_string());
        if !viewers.contains_key(&login) {
            viewers.insert(login.clone(), load_me(conn, &login)?);
        }
        let viewer = &viewers[&login];
        let mut participants = i.participants.clone();
        participants.extend(mention_participants(conn, id, viewer)?);
        let d = derive(
            &i.pr,
            &participants,
            &i.reviews,
            &i.threads,
            &i.checks,
            &i.events,
            viewer,
            now,
        );
        upsert.execute(params![
            id,
            d.my_role.as_str(),
            d.bucket.as_str(),
            d.reason.as_str(),
            d.reasons_json(),
            d.urgency,
            d.is_stale,
            now
        ])?;
        written += 1;
    }
    Ok(written)
}

/// MENTIONED participants for `me`: comments by someone else (not a muted
/// bot) that mention my login or one of my teams, newer than anything I have
/// said on the PR myself (a reply or a review answers the mention).
pub fn mention_participants(conn: &Connection, pr_id: &str, me: &Me) -> DbResult<Vec<Participant>> {
    use crate::inbox::mention::names_me;
    let mine: Option<String> = conn.query_row(
        "SELECT max(t) FROM (
           SELECT created_at AS t FROM comment WHERE pr_id = ?1 AND lower(author_login) = lower(?2)
           UNION ALL
           SELECT submitted_at FROM review WHERE pr_id = ?1 AND lower(author_login) = lower(?2))",
        params![pr_id, me.login],
        |r| r.get(0),
    )?;
    let rows = conn
        .prepare(
            "SELECT author_login, mentions, created_at FROM comment
             WHERE pr_id = ?1 AND mentions IS NOT NULL",
        )?
        .query_map([pr_id], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out: Vec<Participant> = Vec::new();
    for (author, mentions, at) in rows {
        if author
            .as_deref()
            .is_some_and(|a| a.eq_ignore_ascii_case(&me.login))
        {
            continue;
        }
        let muted = author.as_deref().is_some_and(|a| {
            me.muted_bots
                .iter()
                .any(|b| !b.trim().is_empty() && b.trim().eq_ignore_ascii_case(a))
        });
        if muted || mine.as_deref().is_some_and(|m| m >= at.as_str()) {
            continue;
        }
        if !names_me(&mentions, &me.login, &me.teams) {
            continue;
        }
        for h in mentions.split(' ') {
            let team = me.teams.iter().find(|t| t.eq_ignore_ascii_case(h));
            let p = if let Some(t) = team {
                Participant {
                    login: t.clone(),
                    role: "MENTIONED".into(),
                    is_team: true,
                }
            } else if h.eq_ignore_ascii_case(&me.login) {
                Participant {
                    login: me.login.clone(),
                    role: "MENTIONED".into(),
                    is_team: false,
                }
            } else {
                continue;
            };
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    Ok(out)
}

/// The login of the enabled extra account that owns this PR's org, if any.
pub fn owner_login(conn: &Connection, pr_id: &str) -> DbResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT a.login FROM pull_request pr
             JOIN repo r ON r.id = pr.repo_id
             JOIN org o ON o.id = r.org_id
             JOIN account a ON a.id = o.account_id
             WHERE pr.node_id = ?1 AND a.enabled = 1",
            [pr_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// The viewer's login: the `me` row, else the first stored account.
pub fn stored_me(conn: &Connection) -> DbResult<Option<String>> {
    let me: Option<String> = conn
        .query_row("SELECT login FROM me WHERE id = 1", [], |r| r.get(0))
        .optional()?;
    if me.is_some() {
        return Ok(me);
    }
    Ok(conn
        .query_row("SELECT login FROM account ORDER BY id LIMIT 1", [], |r| {
            r.get(0)
        })
        .optional()?)
}

/// The after-hook for `sync::detail::sync_details` and
/// `db::detail::store_detail_then`: recomputes `pr_derived` for the
/// batch's PR ids inside the batch's transaction, as the stored viewer at
/// `now` (`YYYY-MM-DDTHH:MM:SSZ`). With no viewer stored yet there is
/// nothing to derive against, so it writes nothing (rather than rolling
/// the stored detail back).
pub fn recompute_hook_at(now: String) -> impl Fn(&Transaction, &[String]) -> DbResult<()> {
    move |tx, ids| {
        let Some(me) = stored_me(tx)? else {
            return Ok(());
        };
        recompute_derived(tx, ids, &me, &now).map(|_| ())
    }
}

/// [`recompute_hook_at`] stamped with the current time.
pub fn recompute_hook(tx: &Transaction, ids: &[String]) -> DbResult<()> {
    recompute_hook_at(crate::db::writers::now_iso())(tx, ids)
}
