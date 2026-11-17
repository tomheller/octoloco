-- muted_bots edge cases in v_inbox (D5, I3, #33).
-- 0005 compared lower(e.actor_login) IN (SELECT lower(value) FROM json_each(...)).
-- Three things went wrong with that:
--   1. A JSON null (or any non-string) entry made the IN list contain NULL,
--      so every non-matching actor gave NULL, NOT NULL is not true, and no
--      event resurfaced at all. Only text entries count now; others are
--      ignored. A setting that is not a JSON array (malformed, a scalar, an
--      object) is treated as no muted bots instead of failing the query.
--   2. " dependabot[bot] " did not mute dependabot[bot]. Entries are trimmed
--      of exactly space, tab, LF and CR (settings.rs trims the same four
--      characters, so the UI and the view agree on what is muted); an entry
--      that is empty after trimming mutes nobody, not even an empty actor.
--      Comparison stays case-insensitive (lower(), #28).
--   3. An event with no actor (NULL actor_login) was suppressed whenever
--      muted_bots had any entry (NULL IN (...) is NULL). A NULL actor never
--      matches a muted entry now.
-- Only the view changes; its 19 columns (17 original, then me_is_author and
-- me_is_participant from 0005) keep their order and meaning. No table data
-- is touched. The view is dropped and recreated; never re-run older raw
-- view SQL over it.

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
            -- Muted bots never resurface: text entries only, trimmed, any case.
            -- NOT EXISTS with "=" never matches a NULL actor or a NULL entry,
            -- unlike NOT (x IN (...)), which turns NULL into "suppress".
            AND NOT EXISTS (
                  SELECT 1 FROM json_each(
                    (SELECT CASE WHEN json_valid(s.value) AND json_type(s.value) = 'array'
                                 THEN s.value ELSE '[]' END
                       FROM (SELECT (SELECT value FROM setting WHERE key = 'muted_bots')
                                    AS value) s)) j
                  WHERE j.type = 'text'
                    AND trim(j.value, ' ' || char(9, 10, 13)) <> ''
                    AND lower(trim(j.value, ' ' || char(9, 10, 13))) = lower(e.actor_login))
        )
     OR (l.disposition = 'SNOOZED' AND l.snoozed_until <= strftime('%Y-%m-%dT%H:%M:%SZ','now'))
  );
