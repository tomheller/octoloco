-- My teams, per account. A review request to a team counts as mine only for
-- the account that belongs to that team. Rows with an empty account_login are
-- unscoped (stored before this change): they apply to every account.
CREATE TABLE my_team_new (
  account_login TEXT NOT NULL DEFAULT '',
  org_login     TEXT NOT NULL,
  team_slug     TEXT NOT NULL,
  refreshed_at  TEXT NOT NULL,
  PRIMARY KEY (account_login, org_login, team_slug)
);
INSERT INTO my_team_new (account_login, org_login, team_slug, refreshed_at)
  SELECT '', org_login, team_slug, refreshed_at FROM my_team;
DROP TABLE my_team;
ALTER TABLE my_team_new RENAME TO my_team;
