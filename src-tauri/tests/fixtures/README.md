# gh fixtures

`gh` JSON used by `FixtureGhClient` and the gh tests. Most files were
recorded from `gh` and sanitized; the closure files (`closure_*.json`) were
written by hand to GitHub's response shape (see their section). Recording
or re-recording is a manual step.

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

## Viewer orgs (S5)

`user_orgs.json` is page 1 of the viewer's orgs, read through the only
shapes the allow-list permits for this read (`user/orgs?per_page=100` or
`...&page=N`, N in 1..=10, no flags). Record it with exactly this command,
pasted as written (the single quotes keep `?` and `&` away from the shell):

    gh api 'user/orgs?per_page=100&page=1' > user_orgs.json

Then sanitize: org logins become made-up names (`example-org`,
`example-labs`, `Widget-Co-2`), `id`/`node_id` become fake values of the
real shape (`O_kgDO...`), descriptions are neutral, and avatar/API URLs are
rebuilt from the fake login and id. The REST shape (array of org objects
with `login`, `id`, `node_id`, `url`, ...) is kept. Further pages, when
recorded, are `user_orgs_2.json`, ... (`FixtureGhClient` key `user_orgs_N`).

## PR detail batch (S11)

`detail_batch.json` is one batched detail response: `detail::batch_query(2)`
sent with two PR node ids as variables, recorded from two public merged PRs
(one human-authored with review threads, one bot-authored). Record it with
an argument array, never a shell string. From a small script (not a shell
line), spawn `gh` with exactly these arguments, one array element each:

    ["api", "graphql", "-f", "query=" + batch_query(2), "-F", "id0=" + ID_A, "-F", "id1=" + ID_B]

where `batch_query(2)` is the text `detail::batch_query(2)` returns and
`ID_A`, `ID_B` are PR node ids that pass `detail::node_id_ok`.

Every id is a variable (`$id0: ID!`, ...), one alias per PR (`p0`, `p1`).
Then sanitize: logins become `octocat`, `hubot`, `example-review-bot`,
`example-deps-bot`, `example-triage-bot` (bots keep `__typename: "Bot"`),
node ids keep their prefix (`PR_kwDO`, `PRR_`, `PRRT_`, `PRRC_`, `IC_`,
`CR_` ...) with a fake body, commit oids become fake 40-hex shas used
consistently, comment bodies become `Sanitized comment body N.`, file paths
become `src/example_N.ts`, and URLs point at `example-org/example-repo`.
Timestamps, check names, review states and the overall shape are kept.
The sanitized PR ids are the ones `detail_tests.rs` asks for.

The `files` node of each PR in `detail_batch.json` (`totalCount` and
`nodes { path additions deletions changeType }`) was ADDED BY HAND after
the recording, when the query began asking for changed files; it uses the
same sanitized `src/example_N.ts` paths. Re-record to replace it.

## PR changed files (U9)

`detail_files.json` and `detail_files_truncated.json` were WRITTEN BY HAND
to GitHub's response shape, NOT recorded live. Each answers
`detail::batch_query(1)` for one fake `PR_kwDOExAmPlEf1lEs...` id (the ones
`detail_files_tests.rs` asks for). `detail_files.json` has six files, one
per `PatchStatus` change type, with `totalCount: 6`.
`detail_files_truncated.json` has one full page of `MAX_FILES` (100) files
and `totalCount: 312`, so the parser reports the list as truncated.
To record live, use the PR detail batch steps above with `batch_query(1)`
and one PR id, then sanitize the same way.

## PR closure state by node id (S4, S11)

**`closure_batch.json` was WRITTEN BY HAND to GitHub's response shape. It
was NOT recorded live** from `gh` or GitHub: no real PR, id, repo or
account is behind it. It answers one `closure::closure_query(4)` request
for four PR node ids sent as variables: one OPEN PR (`c0`), one MERGED PR
(`c1`), one CLOSED-unmerged PR (`c2`) and one id whose PR was deleted
(`c3`). The deleted one is `null` under `data`, with GitHub's partial-data
error next to it: `{"type": "NOT_FOUND", "path": ["c3"], ...}`, in
GitHub's order and keys (`data` then `errors`, each error with `type`,
`path`, `locations` and `message`). Every id is a fake
`PR_kwDOExAmPl...` id (the ones `closure_tests.rs` asks for).

`closure_rate_limited.json` and `closure_rate_limited_reset.json` are also
WRITTEN BY HAND, not recorded live. The first is GitHub's documented
GraphQL rate-limit body: one `RATE_LIMITED` error with a `type` and a
`message` and no reset time (GitHub puts none in the error), so the
closure path reports `RateLimited { reset: 0 }`. The second adds a
`data.rateLimit` object with `resetAt` (GitHub's `RateLimit` shape and
`YYYY-MM-DDTHH:MM:SSZ` DateTime), the only place a GraphQL body carries a
reset; the closure path reports that instant as epoch seconds.

### Recording steps (to replace the hand-written batch with a live one)

Record with an argument array, never a shell string. From a small script
(not a shell line), spawn `gh` with exactly these arguments, one array
element each:

    ["api", "--hostname", "github.com", "graphql",
     "-f", "query=" + closure_query(4),
     "-F", "id0=" + ID_OPEN,
     "-F", "id1=" + ID_MERGED,
     "-F", "id2=" + ID_CLOSED,
     "-F", "id3=" + ID_DELETED]

where `closure_query(4)` is the text `closure::closure_query(4)` returns and
every id passes `detail::node_id_ok`. This is a read-only query the
allow-list in `src/gh/allowlist.rs` permits. gh prints the body on stdout
and exits 1 because of the `errors` entry; keep the stdout as-is (a JSON
object with a non-empty `errors` array is what
`runner::run_env_graphql_body` tolerates on a non-zero exit). Then sanitize: every node id becomes a fake
`PR_kwDOExAmPl...` id (the ones `closure_tests.rs` asks for, the NOT_FOUND
message quoting the deleted one), timestamps may stay, and nothing else (no
tokens, logins or repo names) is in the response. Check with `git diff`
before committing, and update this section to say the file was recorded.
