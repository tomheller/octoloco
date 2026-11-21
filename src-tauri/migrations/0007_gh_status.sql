-- Latest gh check result (R4: the UI renders from SQLite only).
-- One row (id = 1), replaced on every check. A failed check keeps only a
-- short typed error code; raw gh output and tokens are never stored.
CREATE TABLE gh_status (
  id             INTEGER PRIMARY KEY CHECK (id = 1),
  installed      INTEGER NOT NULL CHECK (installed IN (0, 1)),
  authenticated  INTEGER NOT NULL CHECK (authenticated IN (0, 1)),
  user_login     TEXT,
  scopes         TEXT NOT NULL DEFAULT '[]',   -- JSON array of scope names
  has_read_org   INTEGER NOT NULL DEFAULT 0 CHECK (has_read_org IN (0, 1)),
  rate_limits    TEXT NOT NULL DEFAULT '[]',   -- JSON array of {resource, remaining, limit, reset}
  checked_at     TEXT NOT NULL,
  error_code     TEXT
);
