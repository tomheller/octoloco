-- Without a me row, activity must not resurface (every actor would look like someone else).
DROP VIEW v_inbox;
CREATE VIEW v_inbox AS
SELECT
  pr.node_id, pr.repo_id, pr.number, pr.title, pr.url, pr.author_login,
  pr.is_draft, pr.ci_state, pr.review_decision, pr.remote_updated_at,
  d.my_role, d.bucket, d.reason, d.urgency, d.is_stale,
  COALESCE(l.pinned, 0)        AS pinned,
  COALESCE(l.disposition,'INBOX') AS disposition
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
            AND e.actor_login IS NOT (SELECT login FROM me WHERE id = 1)
            AND NOT (e.actor_login IN (   -- muted bots never resurface
                  SELECT value FROM json_each(
                    COALESCE((SELECT value FROM setting WHERE key = 'muted_bots'), '[]'))))
        )
     OR (l.disposition = 'SNOOZED' AND l.snoozed_until <= strftime('%Y-%m-%dT%H:%M:%SZ','now'))
  );
