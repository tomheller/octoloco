-- One private follow-up reminder per PR (I14). Local only. Like pr_note
-- there is no foreign key, so remote upserts never touch these rows.

CREATE TABLE pr_reminder (
  pr_id      TEXT PRIMARY KEY,
  due_at     TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
