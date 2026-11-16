# octoloco spec

Every requirement is a row with an id. Agents build against approved rows; commits cite the ids they serve. `pullboard spec check` lints this file.

Statuses: approved = decided · draft = proposed · pending = open question · fact = true today · wont = won't build, decided and kept · retired = no longer applies, kept. Ids are permanent: never delete or renumber a row. Tiers: must · aim.

Write each requirement as one row under its section, in this format. The fence keeps the example out of the spec, so no placeholder id is ever committed; your own rows go below, outside it.

```text
- G1 [draft, must] The first thing the client needs, in one line. | gate: the test that proves it
- K1 [draft, must] A constraint, e.g. runs locally with no account. | gate: review
```

## G · Goals: what the client asked for

## K · Constraints

## R · Hard rules
- R1 [approved, must] The app never changes GitHub state: only allow-listed read operations run, and mutations or non-GET `gh api` calls are rejected. | gate: src-tauri/src/gh/allowlist.rs
- R2 [approved, must] `gh` and `git` are spawned with argument arrays, never through a shell string. | gate: src-tauri/src/gh/runner.rs
- R3 [approved, must] Tokens and credentials are never logged or read directly; all auth goes through `gh`. | gate: review
- R4 [approved, must] The UI renders from SQLite only; `gh`/network work happens in background tasks. | gate: review

## D · Data
- D1 [draft, must] Remote data and local state live in separate tables; a re-sync never alters pr_local_state. | gate: src-tauri/src/db/local_state_tests.rs
- D2 [draft, must] Migrations apply idempotently starting from docs/schema.sql. | gate: src-tauri/src/db/migrations_tests.rs
- D3 [draft, aim] Settings have defaults and persist: stale_days, sync_interval_s, worktree_root, worktree_layout, muted_bots.

## S · Sync
- S1 [draft, must] Discovery uses a bounded number of GraphQL search queries per org per cycle, not per-repo calls. | gate: src-tauri/src/sync/discovery_tests.rs
- S2 [draft, must] PR detail is fetched only when updatedAt/head sha changed or the PR is opened. | serves: S1
- S3 [draft, must] Rate limits are sampled and respected with back-off. | gate: src-tauri/src/gh/rate_limit_tests.rs
- S4 [draft, aim] Closed/merged PRs are detected by a closure sweep.

## I · Inbox
- I1 [draft, must] Each open PR is classified NEEDS_ME / WAITING with one primary reason, per docs/sync-design.md section 2. | gate: src-tauri/src/inbox/derive_tests.rs
- I2 [draft, must] Team review requests count as requests to me; bot activity counts toward resurfacing unless the bot is muted. | serves: I1
- I3 [draft, must] A done PR resurfaces on others' activity after the handled watermark; a snoozed PR also resurfaces when its timer ends. | gate: src-tauri/src/inbox/resurface_tests.rs

## W · Worktrees
- W1 [draft, must] The main clone's working tree is never modified; worktrees are created under the configurable central root (default ~/worktrees). | gate: src-tauri/src/git/worktree_tests.rs
- W2 [draft, must] A worktree is never removed without confirmation and a clean-status check.

## U · UI
- U1 [draft, must] Inbox view with Needs me, Pinned, Waiting and Done sections, reason chips and keyboard navigation.
- U2 [draft, aim] PR detail pane with "changed since you last looked".
