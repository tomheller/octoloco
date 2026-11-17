# gh fixtures

Recorded `gh` JSON used by `FixtureGhClient`. Re-recording is a manual step.

1. Run a read-only call, e.g. `gh api user > viewer.json` or `gh api rate_limit > rate_limit.json`.
2. Sanitize before committing: replace logins, ids, emails, org and repo names
   with placeholders (`octocat`, `example-org`), and drop private repo content.
3. Never commit tokens, `gh auth status` output with token lines, or the gh
   environment. Check with `git diff` before you commit.
4. Only record calls the allow-list in `src/gh/allowlist.rs` permits.

## Discovery search pages (S6)

`search_*.json` are pages of `gh api graphql -f query=<discovery::SEARCH_QUERY>
-F q=<search string> [-F after=<cursor>]`, sanitized to `example-org`
placeholders: `search_involves_1/2.json` (two pages joined by a cursor),
`search_review_requested.json` and `search_author.json` (empty).

Each PR node carries its GraphQL node `id` and `repository { id }` (the keys
the db upserts on). They are sanitized but keep GitHub's real shape:
`PR_kwDO...` for pull requests and `R_kgDO...` for repositories, with the same
PR or repo keeping the same id across pages (PR 12 appears in both
`search_involves_1.json` and `search_review_requested.json`). Re-recordings
must keep these fields; a missing or empty id fails `parse_page`.
