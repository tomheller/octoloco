-- Participant logins are case-insensitive, as on GitHub (S7, #23).
-- "Bob" and "bob" are one participant: the login is stored folded to
-- lower case and compared with COLLATE NOCASE, so the primary key
-- (pr_id, login, role) treats them as one row. The login must also be
-- in the GitHub login alphabet (ASCII letters, digits, '-', '_' for team
-- slugs, '/' for teams, '[bot]' suffix), so control characters and NUL
-- can never be stored. The writer enforces the exact grammar; this is
-- the schema backstop.
-- The table is rebuilt (SQLite cannot change a collation in place);
-- nothing references pr_participant. Existing rows are kept, folded to
-- lower case; rows that differ only in case merge into one, and rows
-- outside the alphabet are remote data, dropped and written again by
-- the next sync.

CREATE TABLE pr_participant_new (
  pr_id   TEXT NOT NULL REFERENCES pull_request(node_id) ON DELETE CASCADE,
  login   TEXT NOT NULL COLLATE NOCASE
          CHECK (length(login) > 0
                 -- SQLite text functions stop at NUL; byte length catches it.
                 AND length(CAST(login AS BLOB)) = length(login)
                 AND (CASE WHEN login GLOB '?*[[]bot]'
                           THEN substr(login, 1, length(login) - 5)
                           ELSE login END) NOT GLOB '*[^a-z0-9/_-]*'),
  role    TEXT NOT NULL CHECK (role IN
            ('AUTHOR','ASSIGNEE','REVIEW_REQUESTED','REVIEWER','MENTIONED')),
  is_team INTEGER NOT NULL DEFAULT 0 CHECK (is_team IN (0, 1)),
  CHECK (
    (is_team = 0 AND instr(login, '/') = 0)
    OR (is_team = 1
        AND role = 'REVIEW_REQUESTED'
        AND instr(login, '/') > 1
        AND instr(login, '/') < length(login)
        AND instr(substr(login, instr(login, '/') + 1), '/') = 0)
  ),
  PRIMARY KEY (pr_id, login, role)
);

INSERT OR IGNORE INTO pr_participant_new (pr_id, login, role, is_team)
SELECT pr_id, lower(login), role, is_team FROM pr_participant
WHERE length(login) > 0
  AND length(CAST(login AS BLOB)) = length(login)
  AND (CASE WHEN lower(login) GLOB '?*[[]bot]'
            THEN substr(lower(login), 1, length(login) - 5)
            ELSE lower(login) END) NOT GLOB '*[^a-z0-9/_-]*'
ORDER BY rowid;

DROP TABLE pr_participant;
ALTER TABLE pr_participant_new RENAME TO pr_participant;
CREATE INDEX idx_participant_login ON pr_participant(login, role);
