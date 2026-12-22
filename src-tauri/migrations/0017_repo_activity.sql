-- When a repo was last pushed to, and whether the account that syncs its org
-- recently contributed to it (S27); both only order and filter the lists.
ALTER TABLE repo ADD COLUMN pushed_at TEXT;
ALTER TABLE repo ADD COLUMN contributed INTEGER NOT NULL DEFAULT 0;
