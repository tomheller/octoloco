-- U81: how far I read what people write about a PR, on this machine only.
-- `part` is 'talk' (the conversation), a review thread's id, or '' for when I
-- first looked at the PR: what was there before that is not new.
CREATE TABLE talk_seen (
  pr_id   TEXT NOT NULL REFERENCES pull_request(node_id) ON DELETE CASCADE,
  part    TEXT NOT NULL,
  seen_at TEXT NOT NULL,
  PRIMARY KEY (pr_id, part)
);
INSERT INTO talk_seen (pr_id, part, seen_at)
  SELECT pr_id, '', last_viewed_at FROM pr_local_state
   WHERE last_viewed_at IS NOT NULL
     AND pr_id IN (SELECT node_id FROM pull_request);
