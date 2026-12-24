-- U73: what the failing checks of the PR's head said about lines, as last
-- read from GitHub (JSON), and for which head.
ALTER TABLE pr_review ADD COLUMN ci_head TEXT;
ALTER TABLE pr_review ADD COLUMN ci_notes TEXT;

-- U75: feedback on my own PR that I ticked off. Local only: resolving the
-- thread on GitHub is another matter. Retention removes the rows.
CREATE TABLE thread_done (
  pr_id     TEXT NOT NULL,
  thread_id TEXT NOT NULL,
  done_at   TEXT NOT NULL,
  PRIMARY KEY (pr_id, thread_id)
);
