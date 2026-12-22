-- S26: v_inbox is recreated from 0012 with one added condition.

DROP VIEW IF EXISTS v_inbox;
CREATE VIEW v_inbox AS
SELECT
  pr.node_id, pr.repo_id, pr.number, pr.title, pr.url, pr.author_login,
  pr.is_draft, pr.ci_state, pr.review_decision, pr.remote_updated_at,
  d.my_role, d.bucket, d.reason, d.urgency, d.is_stale,
  COALESCE(l.pinned, 0)        AS pinned,
  COALESCE(l.disposition,'INBOX') AS disposition,
  COALESCE(lower(pr.author_login) = (SELECT lower(login) FROM v_pr_me WHERE pr_id = pr.node_id), 0)
                               AS me_is_author,
  EXISTS (SELECT 1 FROM pr_participant p
          WHERE p.pr_id = pr.node_id
            AND lower(p.login) = (SELECT lower(login) FROM v_pr_me WHERE pr_id = pr.node_id))
                               AS me_is_participant
FROM pull_request pr
JOIN pr_derived d      ON d.pr_id = pr.node_id
JOIN repo r            ON r.id = pr.repo_id AND r.is_ignored = 0 AND r.is_archived = 0 AND r.is_muted = 0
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
            AND EXISTS (SELECT 1 FROM v_pr_me WHERE pr_id = pr.node_id AND login IS NOT NULL)   -- no me row: nothing resurfaces
            AND lower(e.actor_login) IS NOT (SELECT lower(login) FROM v_pr_me WHERE pr_id = pr.node_id)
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
  )
  -- S26: with "hide drafts" on, a draft shows only when I pinned it.
  AND (pr.is_draft = 0 OR COALESCE(l.pinned, 0) = 1
       OR (SELECT value FROM setting WHERE key = 'hide_drafts') IS NOT 'true');
