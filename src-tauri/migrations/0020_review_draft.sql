-- U62 to U65: comments waiting in the review view, the unsent summary, and
-- where exactly a thread on GitHub sits. Drafts are the user's own words and
-- leave this machine only when a review is submitted (R5).

CREATE TABLE review_draft (
  id         INTEGER PRIMARY KEY,
  pr_id      TEXT NOT NULL,
  path       TEXT NOT NULL,
  old_blob   TEXT,            -- the file's two versions when it was written,
  new_blob   TEXT,            -- to find its lines again after a push
  anchor     TEXT NOT NULL,   -- JSON: the file, lines, or an area of an image
  body       TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE INDEX idx_review_draft_pr ON review_draft(pr_id, id);

ALTER TABLE pr_review ADD COLUMN draft_body TEXT;

ALTER TABLE review_thread ADD COLUMN on_old_side INTEGER NOT NULL DEFAULT 0;
ALTER TABLE review_thread ADD COLUMN start_line INTEGER;
ALTER TABLE review_thread ADD COLUMN start_on_old_side INTEGER NOT NULL DEFAULT 0;
