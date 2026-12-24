# Octoloco: sync and inbox design (draft v0.1)

Read-only against GitHub (a submitted review is the one exception, SPEC R5, and not part of the sync). All reads go through `gh` (`gh api graphql`, `gh pr ...`).

## 1. Sync strategy (50+ repos, 2-3 orgs)

Sync by **query**, not by repo.

**Tier 1: discovery (cheap, every ~2 min and on window focus)**
One GraphQL `search(type: ISSUE)` per org per query:
- `is:pr is:open org:X involves:@me` (author, assignee, reviewer, mentioned, commenter)
- `is:pr is:open org:X review-requested:@me`
- `is:pr is:open org:X author:@me`

Request only summary fields: id, number, repo, title, author, isDraft,
updatedAt, headRefOid, reviewDecision, mergeable, mergeStateStatus,
statusCheckRollup.state, reviewRequests, assignees, labels.

Cost: about 3 queries x 3 orgs = ~9 calls per cycle, paginated.

**Tier 2: detail (only when needed)**
Fetch reviews, review threads, comments, timeline items and check runs for a
PR only if `updatedAt` or `headRefOid` differs from `pull_request.remote_updated_at`
/ `head_sha`, or the user opens the PR. Batch several PRs into one GraphQL
query using aliases (`pr1: node(id: ...)`, ...).

**Tier 3: closure sweep (every ~10 min)**
PRs that are in the DB as OPEN but absent from Tier 1 results: query by node id
to learn whether they were merged, closed, or the user lost involvement. Update state.

**Rate-limit discipline**
- Sample `gh api rate_limit` each cycle into `rate_limit_log`.
- GraphQL budget is points-based (5,000/h); search REST has a much lower limit.
  So prefer the GraphQL `search` field, and never use `gh pr list` per repo.
- Back off (double the interval) when remaining < 20%; pause when < 5%.
- Repos with `is_ignored = 1` are excluded client-side. If an org is huge,
  add `-repo:org/noisy` qualifiers built from the ignore list.

**Failure handling**
- UI always renders from SQLite. Show "last synced" + error banner.
- `gh` missing or unauthenticated: setup screen with `gh auth login` hint.
- Each sync cycle runs in one transaction per PR batch.

## 2. Inbox logic ("needs me" / "waiting" / done)

Computed in Rust after each sync into `pr_derived`. Keep it as a pure function
`derive(pr, participants, reviews, threads, checks, events, me, now) -> Derived`
with unit tests. Rules are in priority order (first match = primary reason).

**If I'm a reviewer (REVIEW_REQUESTED or REVIEWER):**
1. Review requested and I haven't reviewed -> NEEDS_ME / REVIEW_REQUESTED
2. I reviewed, then a re-request event for me -> NEEDS_ME / RE_REVIEW_REQUESTED
3. My last review's `commit_sha` != `head_sha` and the PR isn't draft -> NEEDS_ME / NEW_COMMITS_SINCE_MY_REVIEW
4. A thread I started has a newer comment from someone else -> NEEDS_ME / NEW_REPLIES_IN_MY_THREADS
5. Otherwise I've reviewed -> WAITING / AWAITING_AUTHOR

**If I'm the author:**
1. `review_decision = CHANGES_REQUESTED` -> NEEDS_ME / CHANGES_REQUESTED
2. `ci_state = FAILURE|ERROR` -> NEEDS_ME / CI_FAILING
3. `mergeable = CONFLICTING` -> NEEDS_ME / MERGE_CONFLICT
4. Unresolved threads with a reply from someone else -> NEEDS_ME / UNRESOLVED_THREADS
5. APPROVED and CI green and CLEAN -> NEEDS_ME / READY_TO_MERGE
6. Draft -> WAITING / DRAFT
7. CI pending -> WAITING / CI_PENDING
8. Otherwise -> WAITING / AWAITING_REVIEWERS

**BOTH** (e.g. I authored and was also asked to review): evaluate both sets, take the
highest-priority NEEDS_ME, and store all matches in `reasons_json`.

Stale flag: open, no activity for `stale_days` (default 7).

## 3. Done / snooze / resurface

- **Mark done** sets `disposition = DONE`, `done_at = now`, and
  `handled_until = max(pr_event.occurred_at)` for that PR (anything up to now is "handled").
- The `v_inbox` view resurfaces a DONE or SNOOZED PR when a *relevant event from someone other than me*
  has `occurred_at > handled_until`.
- A snoozed PR also resurfaces when `snoozed_until` passes.
- Merged or closed PRs drop out of the inbox automatically (state != OPEN).
- Pin is independent of disposition: pinned PRs always sort to the top of their bucket.
- Caveat: the view's "me" lookup uses `SELECT login FROM account LIMIT 1`. With
  multiple accounts, pass `me` as a parameter instead.

## 4. "Changed since you last looked"

On opening a PR, store `last_viewed_at` and `last_viewed_sha`. In the detail pane:
- "N new commits" = commits since `last_viewed_sha`
- new reviews/comments/events = `pr_event.occurred_at > last_viewed_at`
Update the viewed fields when the pane closes or after a few seconds of focus.

## 5. Worktrees

- Clone mapping: scan `clone_root` paths, read `git remote -v`, match to `repo.full_name`,
  and set `repo.local_path`. Re-scan on demand.
- "Open in worktree": `git fetch origin pull/<n>/head:<local-branch>` (or fetch the head
  branch for same-repo PRs), then `git worktree add <worktree_root>/<repo>/pr-<n> <branch>`.
  Record in `worktree`. Never modify the main clone's working tree.
- Reconcile with `git worktree list --porcelain` on startup. Offer cleanup for worktrees
  whose PR is merged or closed. Removal always asks for confirmation (uncommitted changes).
- Fork PRs: fetch from `pull/<n>/head`; the branch is read-only for review purposes.

## 6. Decisions

1. **Worktrees:** central location, default `~/worktrees`, configurable via settings
   (`worktree_root`, `worktree_layout`).
2. **Team reviews count as mine.** Refresh team membership (`my_team`) on startup and daily
   (`gh api user/teams`, needs `read:org`). A `REVIEW_REQUESTED` for `org/team` where I'm a member
   is treated as requested of me.
3. **Others' drafts:** shown, but in WAITING / DRAFT (collapsed), not NEEDS_ME. (Assumed, to confirm.)
4. **Bot activity counts** toward resurfacing and reasons (`pr_event.actor_is_bot`). Bots can be
   muted individually via the `muted_bots` setting.

## 7. Still open

- Retention: keep merged/closed PRs for N days for search?
- Multi-account support (the `v_inbox` "me" lookup assumes one account).
