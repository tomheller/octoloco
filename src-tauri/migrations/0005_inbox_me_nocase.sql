-- `me`, authors, participants and muted bots match whatever their case (S7, D5, #28).
-- GitHub logins are case-insensitive: "Tom" and "tom" are one person, and
-- "Dependabot[bot]" is muted by a "dependabot[bot]" entry in muted_bots.
-- Every login comparison in v_inbox folds both sides with lower().
--
-- The view also exposes me_is_author and me_is_participant, the
-- case-insensitive match of `me` against pull_request.author_login (kept
-- in display case) and pr_participant.login. The earlier columns are
-- unchanged and in the same order.
--
-- pr_participant.login is tightened: it must be stored as TEXT (a BLOB
-- passes length and GLOB checks byte for byte, so NUL, upper case or
-- control bytes could slip in from a raw writer) and each part is capped
-- in the schema, not only in Rust (same limits as db::discovery): a plain
-- user login is at most 39 characters; a bot login is at most 39 plus
-- the 5-character "[bot]" suffix (44); a team is "org/slug" with the org
-- at most 39 and the slug at most 100. The table is rebuilt (SQLite
-- cannot add CHECKs in place). Rows meeting the new rules are copied
-- unchanged; a row breaking them is remote data, dropped and written
-- again by the next sync.
--
-- v_inbox refers to pr_participant from here on, so this file cannot be
-- re-run as raw SQL as is, and any future rebuild of pr_participant must
-- DROP VIEW v_inbox first and recreate it afterwards.

CREATE TABLE pr_participant_new (
  pr_id   TEXT NOT NULL REFERENCES pull_request(node_id) ON DELETE CASCADE,
  login   TEXT NOT NULL COLLATE NOCASE
          CHECK (typeof(login) = 'text'
                 AND length(login) > 0
                 AND length(login) <= 140
                 -- SQLite text functions stop at NUL; byte length catches it.
                 AND length(CAST(login AS BLOB)) = length(login)
                 AND (CASE WHEN login GLOB '?*[[]bot]'
                           THEN substr(login, 1, length(login) - 5)
                           ELSE login END) NOT GLOB '*[^a-z0-9/_-]*'),
  role    TEXT NOT NULL CHECK (role IN
            ('AUTHOR','ASSIGNEE','REVIEW_REQUESTED','REVIEWER','MENTIONED')),
  is_team INTEGER NOT NULL DEFAULT 0 CHECK (is_team IN (0, 1)),
  CHECK (
    (is_team = 0 AND instr(login, '/') = 0
        -- plain login <= 39; "[bot]" login <= 39 + 5
        AND length(login) <= (CASE WHEN login GLOB '?*[[]bot]' THEN 44 ELSE 39 END))
    OR (is_team = 1
        AND role = 'REVIEW_REQUESTED'
        AND instr(login, '/') > 1
        AND instr(login, '/') < length(login)
        AND instr(substr(login, instr(login, '/') + 1), '/') = 0
        AND instr(login, '/') - 1 <= 39                  -- org
        AND length(login) - instr(login, '/') <= 100)    -- slug
  ),
  PRIMARY KEY (pr_id, login, role)
);

INSERT INTO pr_participant_new (pr_id, login, role, is_team)
SELECT pr_id, login, role, is_team FROM pr_participant
WHERE typeof(login) = 'text'
  AND length(login) <= 140
  AND ((is_team = 0
        AND length(login) <= (CASE WHEN login GLOB '?*[[]bot]' THEN 44 ELSE 39 END))
    OR (is_team = 1
        AND instr(login, '/') - 1 <= 39
        AND length(login) - instr(login, '/') <= 100))
ORDER BY rowid;

DROP TABLE pr_participant;
ALTER TABLE pr_participant_new RENAME TO pr_participant;
CREATE INDEX idx_participant_login ON pr_participant(login, role);

DROP VIEW IF EXISTS v_inbox;
CREATE VIEW v_inbox AS
SELECT
  pr.node_id, pr.repo_id, pr.number, pr.title, pr.url, pr.author_login,
  pr.is_draft, pr.ci_state, pr.review_decision, pr.remote_updated_at,
  d.my_role, d.bucket, d.reason, d.urgency, d.is_stale,
  COALESCE(l.pinned, 0)        AS pinned,
  COALESCE(l.disposition,'INBOX') AS disposition,
  COALESCE(lower(pr.author_login) = (SELECT lower(login) FROM me WHERE id = 1), 0)
                               AS me_is_author,
  EXISTS (SELECT 1 FROM pr_participant p
          WHERE p.pr_id = pr.node_id
            AND lower(p.login) = (SELECT lower(login) FROM me WHERE id = 1))
                               AS me_is_participant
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
            AND EXISTS (SELECT 1 FROM me WHERE id = 1)   -- no me row: nothing resurfaces
            AND lower(e.actor_login) IS NOT (SELECT lower(login) FROM me WHERE id = 1)
            AND NOT (lower(e.actor_login) IN (   -- muted bots never resurface, any case
                  SELECT lower(value) FROM json_each(
                    COALESCE((SELECT value FROM setting WHERE key = 'muted_bots'), '[]'))))
        )
     OR (l.disposition = 'SNOOZED' AND l.snoozed_until <= strftime('%Y-%m-%dT%H:%M:%SZ','now'))
  );
