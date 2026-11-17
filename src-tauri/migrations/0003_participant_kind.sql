-- Team review requests are stored distinctly from user requests (S7).
-- A team row has is_team = 1, a login shaped "org/team-slug", and role
-- REVIEW_REQUESTED only; a user row has is_team = 0 and a login without '/'.
-- The shapes are disjoint, so a user and a team can never share a row.
-- SQLite cannot add CHECKs in place, so the table is rebuilt; nothing
-- references pr_participant. Rows that break the new rules are remote data
-- and are dropped; the next sync writes them again in the new shape.

CREATE TABLE pr_participant_new (
  pr_id   TEXT NOT NULL REFERENCES pull_request(node_id) ON DELETE CASCADE,
  login   TEXT NOT NULL CHECK (length(trim(login)) > 0 AND login = trim(login)),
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

INSERT INTO pr_participant_new (pr_id, login, role, is_team)
SELECT pr_id, login, role, is_team FROM pr_participant
WHERE length(trim(login)) > 0 AND login = trim(login)
  AND (
    (is_team = 0 AND instr(login, '/') = 0)
    OR (is_team = 1
        AND role = 'REVIEW_REQUESTED'
        AND instr(login, '/') > 1
        AND instr(login, '/') < length(login)
        AND instr(substr(login, instr(login, '/') + 1), '/') = 0)
  );

DROP TABLE pr_participant;
ALTER TABLE pr_participant_new RENAME TO pr_participant;
CREATE INDEX idx_participant_login ON pr_participant(login, role);
