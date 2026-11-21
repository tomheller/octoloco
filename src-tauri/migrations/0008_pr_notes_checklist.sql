-- Private per-PR notes and checklists (D9). Local only: nothing here is
-- ever sent to GitHub. Like pr_local_state there is no foreign key, so a
-- remote upsert or cache purge of pull_request never touches these rows.

CREATE TABLE pr_note (
  pr_id      TEXT PRIMARY KEY,
  body       TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE pr_checklist_item (
  pr_id    TEXT NOT NULL,
  position INTEGER NOT NULL CHECK (position >= 0),
  label    TEXT NOT NULL CHECK (length(trim(label)) > 0),
  checked  INTEGER NOT NULL DEFAULT 0 CHECK (checked IN (0, 1)),
  PRIMARY KEY (pr_id, position)
);
