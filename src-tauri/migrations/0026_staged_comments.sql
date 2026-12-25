-- U82: comments an assistant outside the app staged over MCP. `staged_by` is
-- its name until the user has checked the comment, then NULL; such a comment
-- is in no review. Ids are never used again (AUTOINCREMENT): another process
-- may remove a comment while the review view still shows it.
CREATE TABLE review_draft_new (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  pr_id      TEXT NOT NULL,
  path       TEXT NOT NULL,
  old_blob   TEXT,
  new_blob   TEXT,
  anchor     TEXT NOT NULL,
  body       TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  thread_id  TEXT,
  is_private INTEGER NOT NULL DEFAULT 0,
  staged_by  TEXT
);
INSERT INTO review_draft_new (id, pr_id, path, old_blob, new_blob, anchor, body, created_at, updated_at, thread_id, is_private)
  SELECT id, pr_id, path, old_blob, new_blob, anchor, body, created_at, updated_at, thread_id, is_private FROM review_draft;
DROP TABLE review_draft;
ALTER TABLE review_draft_new RENAME TO review_draft;
CREATE INDEX idx_review_draft_pr ON review_draft(pr_id, id);
