-- U68, U70: a waiting comment may answer a thread on GitHub, or be a private
-- note that is never sent.
ALTER TABLE review_draft ADD COLUMN thread_id TEXT;
ALTER TABLE review_draft ADD COLUMN is_private INTEGER NOT NULL DEFAULT 0;
