-- Time-boxed review session history (D10). One row per PR worked in a session:
-- the unscaled estimate, the minutes it really took and how it ended. Local
-- only; no foreign key to pull_request, so history outlives the PR rows.
CREATE TABLE review_session_pr (
  id          INTEGER PRIMARY KEY,
  session_id  TEXT NOT NULL,
  pr_id       TEXT NOT NULL,
  reason      TEXT NOT NULL,
  est_min     REAL NOT NULL CHECK (est_min > 0),
  actual_min  REAL NOT NULL CHECK (actual_min >= 0),
  outcome     TEXT NOT NULL CHECK (outcome IN ('DONE', 'SKIPPED')),
  finished_at TEXT NOT NULL
);
CREATE INDEX review_session_pr_finished ON review_session_pr (finished_at DESC);
