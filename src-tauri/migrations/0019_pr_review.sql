-- U58 to U60: the review view's own memory. Local only: nothing here is ever
-- sent to GitHub. Like pr_note there is no foreign key, so a sync or a cache
-- purge of pull_request never touches these rows; retention removes them.

-- The head the user last marked reviewed, and what the clone fetched last.
CREATE TABLE pr_review (
  pr_id         TEXT PRIMARY KEY,
  reviewed_head TEXT,
  reviewed_at   TEXT,
  fetched_head  TEXT,
  fetched_base  TEXT          -- the base branch's name
);

-- A file marked viewed, as the version (git blob) it had then: another
-- version of it is not viewed.
CREATE TABLE pr_file_viewed (
  pr_id     TEXT NOT NULL,
  path      TEXT NOT NULL,
  blob      TEXT NOT NULL,
  viewed_at TEXT NOT NULL,
  PRIMARY KEY (pr_id, path)
);
