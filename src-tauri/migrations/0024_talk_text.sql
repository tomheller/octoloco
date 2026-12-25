-- U78: what people wrote about a PR, in full: its description (the `body`
-- column was there but never filled), review summaries and general comments.
-- Markdown; comments on lines keep only their preview.
ALTER TABLE review ADD COLUMN body TEXT;
ALTER TABLE comment ADD COLUMN body TEXT;
-- How many there are on GitHub; the sync reads the newest 100 of each.
ALTER TABLE pull_request ADD COLUMN threads_total INTEGER;
ALTER TABLE pull_request ADD COLUMN comments_total INTEGER;
-- The head branch is in a fork, so no other PR builds on it (U76, U77).
ALTER TABLE pull_request ADD COLUMN is_fork INTEGER NOT NULL DEFAULT 0;
-- The newest comment there was when a thread was ticked off (U75): a later
-- answer opens it again.
ALTER TABLE thread_done ADD COLUMN seen_at TEXT;
-- Every open PR is read once more, to fill these in.
UPDATE sync_state SET etag = NULL
 WHERE scope IN (SELECT 'detail:' || node_id FROM pull_request WHERE state = 'OPEN');
