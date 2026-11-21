-- Per-file changed-files data for a PR (U9 part 5). Remote data: a re-sync
-- replaces a PR's rows; deleting the pull_request row cascades them.

CREATE TABLE pr_file (
  pr_id     TEXT NOT NULL REFERENCES pull_request(node_id) ON DELETE CASCADE,
  path      TEXT NOT NULL,
  additions INTEGER NOT NULL,
  deletions INTEGER NOT NULL,
  status    TEXT NOT NULL CHECK (status IN
              ('added','modified','removed','renamed','copied','changed')),
  PRIMARY KEY (pr_id, path)
);
