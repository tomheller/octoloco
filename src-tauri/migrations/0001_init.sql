-- Octoloco local DB schema (SQLite). Draft v0.1
-- Principles:
--   * Remote data (from gh) and local state are kept in SEPARATE tables so a
--     re-sync can never clobber done/snooze/pin/read state.
--   * GitHub node_id (global GraphQL id) is the primary key for remote entities.
--   * Timestamps are ISO-8601 UTC text (sortable, readable).
--   * App is read-only against GitHub: nothing here is ever written back.

-- Connection pragmas (WAL, foreign_keys, busy_timeout) are set in db::open, not here.

------------------------------------------------------------------------------
-- Accounts / orgs / repos
------------------------------------------------------------------------------

CREATE TABLE account (
  id          INTEGER PRIMARY KEY,
  host        TEXT NOT NULL DEFAULT 'github.com',   -- GHE support later
  login       TEXT NOT NULL,                        -- "me" for inbox logic
  node_id     TEXT,
  UNIQUE (host, login)
);

-- Teams I belong to, so review requests to a team count as requests to me.
CREATE TABLE my_team (
  org_login   TEXT NOT NULL,
  team_slug   TEXT NOT NULL,
  refreshed_at TEXT NOT NULL,
  PRIMARY KEY (org_login, team_slug)
);

CREATE TABLE org (
  id          INTEGER PRIMARY KEY,
  account_id  INTEGER NOT NULL REFERENCES account(id) ON DELETE CASCADE,
  login       TEXT NOT NULL,                        -- org or user login
  enabled     INTEGER NOT NULL DEFAULT 1,           -- sync this org?
  UNIQUE (account_id, login)
);

CREATE TABLE repo (
  id               INTEGER PRIMARY KEY,
  node_id          TEXT UNIQUE,
  org_id           INTEGER NOT NULL REFERENCES org(id) ON DELETE CASCADE,
  name             TEXT NOT NULL,
  full_name        TEXT NOT NULL,                   -- "org/name"
  default_branch   TEXT,
  is_archived      INTEGER NOT NULL DEFAULT 0,
  is_ignored       INTEGER NOT NULL DEFAULT 0,      -- user mute: never in inbox
  local_path       TEXT,                            -- main clone, if mapped
  last_seen_at     TEXT,
  UNIQUE (org_id, name)
);

-- Workspaces: custom repo groups (orgs are implicit groups in the UI)
CREATE TABLE workspace (
  id          INTEGER PRIMARY KEY,
  name        TEXT NOT NULL UNIQUE,
  sort_order  INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE workspace_repo (
  workspace_id INTEGER NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
  repo_id      INTEGER NOT NULL REFERENCES repo(id) ON DELETE CASCADE,
  PRIMARY KEY (workspace_id, repo_id)
);

------------------------------------------------------------------------------
-- Remote data: pull requests and children (overwritten by sync)
------------------------------------------------------------------------------

CREATE TABLE pull_request (
  node_id              TEXT PRIMARY KEY,
  repo_id              INTEGER NOT NULL REFERENCES repo(id) ON DELETE CASCADE,
  number               INTEGER NOT NULL,
  title                TEXT NOT NULL,
  body                 TEXT,
  url                  TEXT NOT NULL,
  author_login         TEXT,
  state                TEXT NOT NULL CHECK (state IN ('OPEN','CLOSED','MERGED')),
  is_draft             INTEGER NOT NULL DEFAULT 0,
  head_ref             TEXT,
  head_sha             TEXT,
  base_ref             TEXT,
  review_decision      TEXT,   -- APPROVED | CHANGES_REQUESTED | REVIEW_REQUIRED | NULL
  mergeable            TEXT,   -- MERGEABLE | CONFLICTING | UNKNOWN
  merge_state_status   TEXT,   -- CLEAN | BLOCKED | BEHIND | DIRTY | UNSTABLE ...
  ci_state             TEXT,   -- statusCheckRollup: SUCCESS | FAILURE | PENDING | ERROR | NULL
  additions            INTEGER,
  deletions            INTEGER,
  changed_files        INTEGER,
  created_at           TEXT NOT NULL,
  remote_updated_at    TEXT NOT NULL,   -- GitHub updatedAt; drives incremental sync
  closed_at            TEXT,
  merged_at            TEXT,
  summary_fetched_at   TEXT NOT NULL,   -- when list-level data was last refreshed
  detail_fetched_at    TEXT,            -- when reviews/threads/checks last refreshed
  UNIQUE (repo_id, number)
);
CREATE INDEX idx_pr_state_updated ON pull_request(state, remote_updated_at DESC);
CREATE INDEX idx_pr_author        ON pull_request(author_login);

-- Who is involved, and how. Role is relative to the PR, login is any user/team.
CREATE TABLE pr_participant (
  pr_id   TEXT NOT NULL REFERENCES pull_request(node_id) ON DELETE CASCADE,
  login   TEXT NOT NULL,                  -- user login or "org/team-slug"
  role    TEXT NOT NULL CHECK (role IN
            ('AUTHOR','ASSIGNEE','REVIEW_REQUESTED','REVIEWER','MENTIONED')),
  is_team INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (pr_id, login, role)
);
CREATE INDEX idx_participant_login ON pr_participant(login, role);

CREATE TABLE review (
  id            TEXT PRIMARY KEY,         -- node_id
  pr_id         TEXT NOT NULL REFERENCES pull_request(node_id) ON DELETE CASCADE,
  author_login  TEXT,
  state         TEXT NOT NULL,            -- APPROVED | CHANGES_REQUESTED | COMMENTED | DISMISSED | PENDING
  commit_sha    TEXT,                     -- what was reviewed (for "new commits since my review")
  submitted_at  TEXT
);
CREATE INDEX idx_review_pr ON review(pr_id, submitted_at);

CREATE TABLE review_thread (
  id                   TEXT PRIMARY KEY,
  pr_id                TEXT NOT NULL REFERENCES pull_request(node_id) ON DELETE CASCADE,
  path                 TEXT,
  line                 INTEGER,
  is_resolved          INTEGER NOT NULL DEFAULT 0,
  is_outdated          INTEGER NOT NULL DEFAULT 0,
  root_author_login    TEXT,
  last_comment_author  TEXT,
  last_comment_at      TEXT,
  comment_count        INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_thread_pr ON review_thread(pr_id, is_resolved);

-- PR-level (issue) comments and thread comments; body stored truncated.
CREATE TABLE comment (
  id            TEXT PRIMARY KEY,
  pr_id         TEXT NOT NULL REFERENCES pull_request(node_id) ON DELETE CASCADE,
  thread_id     TEXT REFERENCES review_thread(id) ON DELETE CASCADE,  -- NULL = PR-level
  author_login  TEXT,
  body_preview  TEXT,
  url           TEXT,
  created_at    TEXT NOT NULL
);
CREATE INDEX idx_comment_pr ON comment(pr_id, created_at);

CREATE TABLE check_run (
  id            TEXT PRIMARY KEY,
  pr_id         TEXT NOT NULL REFERENCES pull_request(node_id) ON DELETE CASCADE,
  head_sha      TEXT NOT NULL,
  name          TEXT NOT NULL,
  status        TEXT,                     -- QUEUED | IN_PROGRESS | COMPLETED
  conclusion    TEXT,                     -- SUCCESS | FAILURE | CANCELLED | ...
  is_required   INTEGER,
  details_url   TEXT,
  completed_at  TEXT
);
CREATE INDEX idx_check_pr ON check_run(pr_id, head_sha);

CREATE TABLE label (
  id        INTEGER PRIMARY KEY,
  repo_id   INTEGER NOT NULL REFERENCES repo(id) ON DELETE CASCADE,
  name      TEXT NOT NULL,
  color     TEXT,
  UNIQUE (repo_id, name)
);
CREATE TABLE pr_label (
  pr_id     TEXT NOT NULL REFERENCES pull_request(node_id) ON DELETE CASCADE,
  label_id  INTEGER NOT NULL REFERENCES label(id) ON DELETE CASCADE,
  PRIMARY KEY (pr_id, label_id)
);

-- Normalized activity timeline. This is what powers:
--   * "resurface when new activity" for Done / Snoozed items
--   * "changed since you last looked" in the detail pane
-- Populated from the PR timeline (commits, reviews, comments, review requests,
-- ready-for-review, force-pushes, check completions, merges).
CREATE TABLE pr_event (
  id          TEXT PRIMARY KEY,           -- node_id, or synthetic "<pr>:<kind>:<ts>"
  pr_id       TEXT NOT NULL REFERENCES pull_request(node_id) ON DELETE CASCADE,
  kind        TEXT NOT NULL,              -- COMMIT_PUSHED | FORCE_PUSHED | REVIEW | COMMENT |
                                          -- REVIEW_REQUESTED | READY_FOR_REVIEW | CHECK_FAILED |
                                          -- CHECK_PASSED | MERGED | CLOSED | REOPENED | CONFLICT
  actor_login TEXT,
  actor_is_bot INTEGER NOT NULL DEFAULT 0, -- bot activity counts toward resurfacing (setting can mute specific bots)
  occurred_at TEXT NOT NULL,
  head_sha    TEXT,
  payload     TEXT                        -- small JSON (e.g. review state, check name)
);
CREATE INDEX idx_event_pr_time ON pr_event(pr_id, occurred_at);

------------------------------------------------------------------------------
-- Local-only state (NEVER overwritten by sync)
------------------------------------------------------------------------------

CREATE TABLE pr_local_state (
  pr_id            TEXT PRIMARY KEY,      -- no FK on purpose: survives cache purges;
                                          -- a cleanup job removes rows for old merged/closed PRs
  disposition      TEXT NOT NULL DEFAULT 'INBOX'
                     CHECK (disposition IN ('INBOX','DONE','SNOOZED')),
  pinned           INTEGER NOT NULL DEFAULT 0,
  done_at          TEXT,                  -- when marked done
  snoozed_until    TEXT,                  -- NULL unless SNOOZED
  -- Resurface watermark: events with occurred_at <= this are "already handled".
  handled_until    TEXT,
  last_viewed_at   TEXT,
  last_viewed_sha  TEXT,                  -- head sha when last opened -> "N new commits"
  note             TEXT
);

-- Per-thread / per-event read tracking is derivable from last_viewed_at; add a
-- dedicated table only if per-comment unread state turns out to be needed.

------------------------------------------------------------------------------
-- Derived inbox state (recomputed in Rust after each sync; see sync-design.md)
------------------------------------------------------------------------------

CREATE TABLE pr_derived (
  pr_id        TEXT PRIMARY KEY REFERENCES pull_request(node_id) ON DELETE CASCADE,
  my_role      TEXT NOT NULL,             -- AUTHOR | REVIEWER | BOTH | NONE
  bucket       TEXT NOT NULL CHECK (bucket IN ('NEEDS_ME','WAITING','IGNORED')),
  reason       TEXT NOT NULL,             -- primary reason code, see below
  reasons_json TEXT,                      -- all matching reason codes, ordered by priority
  urgency      INTEGER NOT NULL DEFAULT 0,
  is_stale     INTEGER NOT NULL DEFAULT 0,
  computed_at  TEXT NOT NULL
);
-- Reason codes
--  Reviewer:  REVIEW_REQUESTED, RE_REVIEW_REQUESTED, NEW_COMMITS_SINCE_MY_REVIEW,
--             NEW_REPLIES_IN_MY_THREADS, MENTIONED
--  Author:    CHANGES_REQUESTED, CI_FAILING, MERGE_CONFLICT, UNRESOLVED_THREADS,
--             READY_TO_MERGE, BEHIND_BASE
--  Waiting:   AWAITING_REVIEWERS, AWAITING_AUTHOR, CI_PENDING, DRAFT
CREATE INDEX idx_derived_bucket ON pr_derived(bucket, urgency DESC);

-- The viewing user. v_inbox cannot take bound parameters, so `me` is a one-row
-- table set by db::set_me before querying (multi-account is deferred).
CREATE TABLE me (
  id     INTEGER PRIMARY KEY CHECK (id = 1),
  login  TEXT NOT NULL
);

-- "Visible in inbox" = effective view combining remote, derived, and local state.
-- A DONE item resurfaces if a relevant event from someone else arrived after
-- handled_until. A SNOOZED item resurfaces at snoozed_until OR on relevant activity.
CREATE VIEW v_inbox AS
SELECT
  pr.node_id, pr.repo_id, pr.number, pr.title, pr.url, pr.author_login,
  pr.is_draft, pr.ci_state, pr.review_decision, pr.remote_updated_at,
  d.my_role, d.bucket, d.reason, d.urgency, d.is_stale,
  COALESCE(l.pinned, 0)        AS pinned,
  COALESCE(l.disposition,'INBOX') AS disposition
FROM pull_request pr
JOIN pr_derived d      ON d.pr_id = pr.node_id
JOIN repo r            ON r.id = pr.repo_id AND r.is_ignored = 0 AND r.is_archived = 0
LEFT JOIN pr_local_state l ON l.pr_id = pr.node_id
WHERE pr.state = 'OPEN'
  AND d.bucket <> 'IGNORED'
  AND (
        COALESCE(l.disposition,'INBOX') = 'INBOX'
     OR EXISTS (   -- resurface on relevant activity by someone other than me
          SELECT 1 FROM pr_event e
          WHERE e.pr_id = pr.node_id
            AND e.occurred_at > COALESCE(l.handled_until, '')
            AND e.kind IN ('COMMIT_PUSHED','FORCE_PUSHED','REVIEW','COMMENT',
                           'REVIEW_REQUESTED','CHECK_FAILED','CONFLICT','READY_FOR_REVIEW')
            AND e.actor_login IS NOT (SELECT login FROM me WHERE id = 1)
            AND NOT (e.actor_login IN (   -- muted bots never resurface
                  SELECT value FROM json_each(
                    COALESCE((SELECT value FROM setting WHERE key = 'muted_bots'), '[]'))))
        )
     OR (l.disposition = 'SNOOZED' AND l.snoozed_until <= strftime('%Y-%m-%dT%H:%M:%SZ','now'))
  );

------------------------------------------------------------------------------
-- Local git: clones and worktrees
------------------------------------------------------------------------------

CREATE TABLE clone_root (            -- folders scanned to map remotes -> clones
  id    INTEGER PRIMARY KEY,
  path  TEXT NOT NULL UNIQUE
);

CREATE TABLE worktree (
  id          INTEGER PRIMARY KEY,
  repo_id     INTEGER NOT NULL REFERENCES repo(id) ON DELETE CASCADE,
  pr_id       TEXT REFERENCES pull_request(node_id) ON DELETE SET NULL,
  path        TEXT NOT NULL UNIQUE,
  branch      TEXT,
  head_sha    TEXT,
  created_at  TEXT NOT NULL,
  removed_at  TEXT                   -- soft-delete; reconcile with `git worktree list`
);

------------------------------------------------------------------------------
-- Sync bookkeeping, filters, settings
------------------------------------------------------------------------------

CREATE TABLE sync_state (
  scope          TEXT PRIMARY KEY,   -- e.g. "search:orgA:involves", "detail:<pr node_id>"
  cursor         TEXT,
  etag           TEXT,
  last_started   TEXT,
  last_success   TEXT,
  last_error     TEXT
);

CREATE TABLE rate_limit_log (
  id          INTEGER PRIMARY KEY,
  sampled_at  TEXT NOT NULL,
  resource    TEXT NOT NULL,        -- graphql | core | search
  remaining   INTEGER,
  limit_total INTEGER,
  reset_at    TEXT
);

CREATE TABLE saved_filter (
  id          INTEGER PRIMARY KEY,
  name        TEXT NOT NULL,
  query_json  TEXT NOT NULL,         -- repos/orgs/labels/authors/buckets/age
  sort_order  INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE setting (
  key    TEXT PRIMARY KEY,
  value  TEXT NOT NULL               -- JSON; e.g. stale_days=7, sync_interval_s=120,
                                     -- worktree_root (default ~/worktrees, user-configurable),
                                     -- worktree_layout (default "{root}/{repo}/pr-{number}"),
                                     -- muted_bots (list of bot logins), editor_cmd, terminal_cmd
);
