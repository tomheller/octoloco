-- U77: when the branch map last read this repo's branches from GitHub.
ALTER TABLE repo ADD COLUMN map_fetched_at TEXT;
