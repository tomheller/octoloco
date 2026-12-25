# octoloco spec

Every requirement is a row with an id. Agents build against approved rows; commits cite the ids they serve.

Statuses: approved = decided · draft = proposed · pending = open question · fact = true today · wont = won't build, decided and kept · retired = no longer applies, kept. Ids are permanent: never delete or renumber a row. Tiers: must · aim.

Write each requirement as one row under its section, in this format. The fence keeps the example out of the spec, so no placeholder id is ever committed; your own rows go below, outside it.

```text
```

## G · Goals: what the client asked for
- G1 [approved, must] One developer reaches inbox zero on GitHub PRs from a single local desktop app. | gate: review
- G2 [approved, must] The app is local-first: it opens and renders from the SQLite cache with no network. | gate: review | serves: R4
- G3 [approved, aim] Review work starts in one action: open a PR's worktree in the user's editor or terminal. | serves: W4
- G4 [approved, aim] The project README says what Octoloco is, how to run it, the gh requirement and the read-only promise. | gate: review

## K · Constraints
- K1 [fact, must] Stack is Tauri 2, Rust stable, Svelte 5 (runes), TypeScript and Vite as an SPA with no SvelteKit. | gate: scripts/gate.sh
- K2 [approved, must] SQLite via rusqlite with WAL: one writer connection and a small read pool. | gate: src-tauri/src/db/connection_tests.rs | serves: D4
- K3 [approved, must] `git` is spawned as a CLI; libgit2 is not used. | gate: review | serves: R2
- K4 [approved, must] Single GitHub account in v1, but `me` is always passed as a parameter, never looked up globally. | gate: src-tauri/src/db/inbox_view_tests.rs | serves: D5
- K5 [approved, must] Required `gh` scopes are `repo` for private repos and `read:org` for teams. | gate: src-tauri/src/gh/check_tests.rs | serves: H3
- K6 [approved, must] Linux is the first target; macOS and Windows follow later. | gate: review | serves: N5
- K7 [approved, must] Every phase ends green on `cargo test`, `cargo clippy`, `pnpm check` and `pnpm test`, with no remote writes added. | gate: scripts/gate.sh
- K8 [approved, must] The app has no AI of its own: no model calls, API keys, model settings or bundled models. An assistant comes in only from outside, over the MCP server. Source: chat, 2026-12-25. | gate: review | serves: U82

## R · Hard rules
- R1 [approved, must] The app never changes GitHub state, except for the writes in R5: only allow-listed read operations run, and any other mutation or non-GET `gh api` call is rejected. | gate: src-tauri/src/gh/allowlist.rs
- R2 [approved, must] `gh` and `git` are spawned with argument arrays, never through a shell string. | gate: src-tauri/src/gh/runner.rs
- R3 [approved, must] Tokens and credentials are never logged or read directly; all auth goes through `gh`. | gate: review
- R4 [approved, must] The UI renders from SQLite only; `gh`/network work happens in background tasks. | gate: review
- R5 [approved, must] The app writes five things to GitHub, each only on the user's click: a review sent from Finish review, an answer to a review thread, resolving or reopening a thread, a general comment on a PR, and asking someone who reviewed my PR to look again. They run through nine fixed GraphQL mutations (create a review, add a file comment to it, submit it, delete the unfinished one, answer a thread, resolve, reopen, comment, request a review) on their own path, as the account that owns the PR and as no other; the read path still refuses every mutation. A review arrives whole or not at all, and anything whose arrival is uncertain is looked up rather than sent twice. | gate: src-tauri/src/gh/review_write_tests.rs | serves: U62

## D · Data
- D1 [approved, must] Remote data and local state live in separate tables; a re-sync never alters pr_local_state. | gate: src-tauri/src/db/local_state_tests.rs
- D2 [approved, must] Migrations apply idempotently starting from docs/schema.sql. | gate: src-tauri/src/db/migrations_tests.rs
- D3 [approved, aim] Settings have defaults and persist: stale_days, sync_interval_s, worktree_root (the code root, default ~/code), muted_bots.
- D4 [approved, must] The DB opens with WAL, `foreign_keys=ON` and a busy timeout, in the Tauri app data dir. | gate: src-tauri/src/db/connection_tests.rs
- D5 [approved, must] `v_inbox` takes `me` as a parameter and excludes events from muted bots. | gate: src-tauri/src/db/inbox_view_tests.rs
- D6 [approved, must] Typed query modules cover repos, PRs, local state and settings, tested on an in-memory DB. | gate: src-tauri/src/db/queries_tests.rs
- D7 [retired, aim] How many days are merged/closed PRs kept for search before the retention job deletes them? Answered by N11: 30 days.
- D8 [approved, must] The signed-in account and PR participants may be GitHub Enterprise Managed User logins (handle, one underscore, alphanumeric shortcode, at most 39 characters in all); org names and search qualifiers keep the strict login alphabet. | gate: src-tauri/src/db/login_tests.rs
- D9 [approved, aim] Users keep private notes and reusable per-PR checklists locally; sync preserves them and never posts them to GitHub. | gate: review
- D10 [approved, aim] Review session history (per PR: reason, estimated and actual minutes, outcome, when) is stored locally and never sent to GitHub; a personal speed factor, the average of actual over estimated minutes clamped to 0.5 to 2, scales later estimates (estimates are stored unscaled; only the last 50 finished PRs count, with at least 3 needed; skipped PRs and PRs left open over 3 hours are ignored). | gate: src-tauri/src/db/review_session_tests.rs | serves: U47

## S · Sync
- S1 [approved, must] Discovery uses a bounded number of GraphQL search queries per org per cycle, not per-repo calls. | gate: src-tauri/src/sync/discovery_tests.rs
- S2 [approved, must] PR detail is fetched only when updatedAt/head sha changed or the PR is opened. | gate: src-tauri/src/sync/detail_tests.rs | serves: S1
- S3 [approved, must] Rate limits are sampled and respected with back-off. | gate: src-tauri/src/gh/rate_limit_tests.rs
- S4 [approved, aim] Closed/merged PRs are detected by a closure sweep.
- S5 [approved, must] Only orgs with `org.enabled` set are synced; the user picks them from the viewer's orgs. | gate: src-tauri/src/sync/org_select_tests.rs
- S6 [approved, must] Discovery runs three queries per org: involves:@me, review-requested:@me and author:@me, paginated. | gate: src-tauri/src/sync/discovery_tests.rs | serves: S1
- S7 [approved, must] Discovery upserts repos, PRs, participants (incl. team requests) and labels without touching local state. | gate: src-tauri/src/sync/local_state_tests.rs | serves: D1
- S8 [approved, must] Sync runs on a settings interval, on window focus and on manual refresh; overlapping syncs are impossible. | gate: src-tauri/src/sync/scheduler_tests.rs
- S9 [approved, must] Sync emits `sync://progress` and `sync://done` events and stores `sync_state`. | gate: src-tauri/src/sync/events_tests.rs
- S10 [approved, must] Back-off doubles the interval when rate limit remaining is under 20% and pauses under 5%. | gate: src-tauri/src/gh/rate_limit_tests.rs | serves: S3
- S11 [approved, must] Detail sync batches several PRs per GraphQL query by node id, using aliases. | gate: src-tauri/src/sync/detail_tests.rs
- S12 [approved, must] Detail sync normalizes reviews, threads, comments, check runs and `pr_event` rows with `actor_is_bot`; fixtures round-trip. | gate: src-tauri/src/sync/normalize_tests.rs
- S13 [approved, must] The closure sweep runs about every 10 minutes and fetches by id each OPEN PR absent from discovery. | gate: src-tauri/src/sync/sweep_tests.rs | serves: S4
- S14 [approved, must] One transaction covers each PR batch; `pr_derived` is recomputed after each sync transaction. | gate: src-tauri/src/sync/tx_tests.rs
- S15 [approved, aim] Repos with `is_ignored = 1` are excluded; huge orgs get `-repo:org/x` qualifiers from the ignore list. | gate: src-tauri/src/sync/discovery_tests.rs
- S16 [approved, aim] Discovery excludes ignored repos and injects `-repo:` qualifiers; users toggle ignore per-repo in the Workspaces view. | gate: src-tauri/src/sync/discovery_tests.rs | serves: S15, U32
- S18 [approved, must] Extra gh accounts are opt-in: only gh's active account syncs until another is enabled in Settings; an org belongs to exactly one account (the first to list it, changeable), and turning an account off turns its orgs off. | gate: src-tauri/src/commands/accounts.rs | serves: S5
- S19 [approved, must] Each sync step runs as the account that owns the data: an enabled extra account's orgs, PR detail, closure sweep, org list, repo catalog and clone use that account's token, read with `gh auth token --user` on demand and kept in memory only (never stored, logged, or on a command line); an account whose token cannot be read is skipped, never run as another account; and an org of an account that is not an enabled extra is read with the primary client while gh is active as that account, and with that account's own token (the same on-demand read) after a `gh auth switch`, so the main account keeps syncing; it is never fetched with another account's credentials, and an account that is not logged in to gh is skipped. | gate: src-tauri/src/commands/routing_tests.rs | serves: S18
- S20 [approved, must] Each PR is judged (reasons, buckets, resurfacing, notifications) with its owning account's login as "me" when that account is an enabled extra, else the single `me`. | gate: src-tauri/src/db/multi_account_tests.rs | serves: S18
- S21 [approved, must] With two or more signed-in accounts, each inbox row shows its owning account, `account:` is a search key (a chip, suggested only then), and the first-run wizard offers the extra accounts' switches and labels each org's owner; search chips of every key narrow the list (values of a key are alternatives, keys are all required). | gate: src/lib/inbox/Inbox.test.ts | serves: S18
- S22 [approved, must] The signed-in account's own namespace is offered in the org list, disabled until chosen, so repos in the personal space sync like an org's: discovery searches `org:<login>` and the repo catalog reads the owner's own repos (`ownerAffiliations: OWNER`, never other orgs' repos); Enterprise Managed User logins are left out. | gate: src-tauri/src/commands/orgs_tests.rs | serves: S5
- S23 [approved, must] Discovery reads each PR's head and base branch names (`headRefName`, `baseRefName`) in the same search query and stores them, so the detail shows where the PR comes from and goes to; a deleted fork leaves the head empty. | gate: src-tauri/src/gh/discovery_tests.rs | serves: S6
- S24 [approved, must] The same search query reads each PR's head commit, review decision, mergeability, merge state, check rollup and added/removed line counts, and every run stores them; CI and merge changes do not move `updatedAt`, so PRs with stored detail are re-derived in that run. An `UNKNOWN` merge answer keeps the last one for the same head. | gate: src-tauri/src/sync/sync_org_tests.rs | serves: I1
- S25 [approved, must] Settings lists checks that do not count as CI failing (one name per line; job name or "workflow / job", case-insensitive, `*` for any text). For a red PR, sync reads the head commit's checks by name and stores the state of the others; with nothing listed no extra call is made, and a failed or partial lookup keeps GitHub's rollup. | gate: src-tauri/src/gh/checks_tests.rs | serves: S24
- S26 [approved, must] A "Hide draft pull requests" setting (off by default) keeps drafts, my own included, out of Needs me, Waiting and Done and their counts; a pinned draft stays; turning it off shows them again without a sync. | gate: src-tauri/src/inbox/hide_drafts_tests.rs | serves: I9
- S27 [approved, must] With each repo list, read when each repo was last pushed to and which repos the syncing account recently contributed to; if the second cannot be read, the earlier marks stay and the list still counts as read.
- S17 [approved, must] A repo catalog pass stores every repo of each enabled org (not only repos with open PRs), best effort and at most every six hours per org; an org just turned on is read at once (after a sync run, or when the Repos view opens), one that failed again after five minutes, and it never fails PR sync. | gate: src-tauri/src/commands/repo_catalog.rs | serves: W12

## I · Inbox
- I1 [approved, must] Each open PR is classified NEEDS_ME / WAITING with one primary reason, per docs/sync-design.md section 2. | gate: src-tauri/src/inbox/derive_tests.rs
- I2 [approved, must] Team review requests count as requests to me; bot activity counts toward resurfacing unless the bot is muted. | gate: src-tauri/src/inbox/derive_tests.rs | serves: I1
- I3 [approved, must] A done PR resurfaces on others' activity after the handled watermark; a snoozed PR also resurfaces when its timer ends. | gate: src-tauri/src/inbox/resurface_tests.rs
- I4 [approved, must] `derive()` is a pure function; it never returns NEEDS_ME for a PR where I am uninvolved. | gate: src-tauri/src/inbox/derive_props.rs
- I5 [approved, must] Every reviewer, author and BOTH reason code has a table-driven test, including priority conflicts. | gate: src-tauri/src/inbox/derive_tests.rs | serves: I1
- I6 [approved, must] BOTH takes the highest-priority NEEDS_ME and stores every match in `reasons_json`. | gate: src-tauri/src/inbox/derive_tests.rs | serves: I1
- I7 [approved, must] Others' drafts show as WAITING / DRAFT, not NEEDS_ME, unless they mention me (I16). | gate: src-tauri/src/inbox/derive_tests.rs | serves: I1
- I8 [approved, must] A PR open with no activity for `stale_days` is flagged stale. | gate: src-tauri/src/inbox/stale_tests.rs
- I9 [approved, must] `inbox_list(filter)` and `inbox_counts()` return correct buckets on fixtures. | gate: src-tauri/src/inbox/query_tests.rs
- I10 [approved, must] `mark_done` and `snooze` set `handled_until` to the latest event time; `snooze`, `pin`, `unpin` and `undo` all work. | gate: src-tauri/src/inbox/disposition_tests.rs
- I11 [approved, must] My own activity never resurfaces a PR. | gate: src-tauri/src/inbox/resurface_tests.rs | serves: I3
- I12 [approved, must] The scheduler tick wakes expired snoozes without waiting for a sync. | gate: src-tauri/src/inbox/snooze_tests.rs | serves: I3
- I13 [approved, must] Pinned PRs sort to the top of their bucket regardless of disposition. | gate: src-tauri/src/inbox/query_tests.rs | serves: U1
- I15 [approved, aim] An open, non-conflicting PR of mine that is BEHIND its base shows the quiet WAITING reason BEHIND_BASE (below CI pending, above awaiting reviewers); it never moves a PR into Needs me. | gate: src-tauri/src/inbox/derive_table_tests.rs | serves: I1
- I16 [approved, must] A comment by someone else (not a muted bot) that @mentions me or one of my teams puts the PR in Needs me as MENTIONED, ranked below replies in my threads, until I reply or review on the PR after it; a mention of someone else or of a team I am not in does nothing, quoted lines, code and email addresses do not count, and handles are read from the full comment text when it is stored. | gate: src-tauri/src/inbox/mention_store_tests.rs | serves: I1
- I14 [approved, aim] Users set local reminders for Waiting PRs; due reminders surface without changing the PR bucket or GitHub state. | gate: review

## W · Worktrees
- W1 [approved, must] The main clone's working tree is never modified; worktrees are created next to their clone, in `<repo>.worktrees/`. | gate: src-tauri/src/git/worktree_tests.rs
- W2 [approved, must] A worktree is never removed without confirmation and a clean-status check. | gate: src-tauri/src/git/remove_tests.rs
- W3 [approved, must] Clone roots are scanned, `git remote -v` is matched to `repo.full_name`, and `repo.local_path` is set. | gate: src-tauri/src/git/clone_scan_tests.rs
- W4 [approved, must] `open_in_worktree` fetches `pull/<n>/head`, runs `git worktree add` at `<clone>.worktrees/pr-<n>`, and records it. | gate: src-tauri/src/git/open_worktree_tests.rs
- W5 [approved, must] On startup, worktrees reconcile with `git worktree list --porcelain`. | gate: src-tauri/src/git/reconcile_tests.rs
- W6 [approved, aim] Worktrees of merged or closed PRs are offered for cleanup, with confirmation and a dirty check. | serves: W2
- W7 [approved, must] Git operations are integration-tested on temp repos: a bare remote, a clone and simulated PR refs. | gate: src-tauri/src/git/worktree_tests.rs
- W8 [approved, must] Opening a worktree confirms path, origin fetch, and launch action; opening in editor is the default. | gate: review | serves: G3, W4
- W9 [approved, must] Worktree creation streams real-time git progress; pressing Esc cancels and cleans up partial directories. | gate: review | serves: W4
- W10 [approved, aim] Unmapped repositories offer a "Locate clone" directory picker, a Clone button and the `git clone` command (over SSH) in the UI. | gate: review | serves: W3
- W11 [approved, must] The code root holds clones at `<root>/<org>/<repo>`; the Clone button (and Clone all) runs `git clone` there over SSH by default, with streamed progress, Esc cancels and removes the partial folder, and the result is stored as `repo.local_path`. | gate: src-tauri/src/commands/repos_tests.rs | serves: W10
- W12 [approved, must] The Repos view lists every repo of the enabled orgs, cloned or not, with Clone and Clone all per org; an enabled org without repos keeps its place and says why (being read, not read yet, failed with the reason, or none), and orgs that are off and gh accounts that are not synced are named below the list. | gate: src/lib/repos/Repos.test.ts | serves: W11
- W13 [approved, must] A failed clone says why (credentials, not found, network, disk), is remembered across views, and can be retried one by one, all at once, or over HTTPS (SSH is tried first); Clone all stops on a failure every repo would share; a clone is made in a `.octoloco-partial` sibling and renamed, so the real path is never half-made, and leftovers are removed at start. | gate: src-tauri/src/git/clone.rs | serves: W11
- W14 [approved, aim] Each org in the Repos view folds away to its header (with its cloned count and Clone all) and stays folded between visits; Expand all and Collapse all handle many orgs at once, and a filter shows every match even in a folded org. | gate: src/lib/repos/ReposCollapse.test.ts | serves: W11
- W15 [approved, must] The Repos view matches the folders on disk to its repos when it opens, when the window is focused again (at most every 30 seconds) and on a Rescan folders click: a clone at `<root>/<org>/<repo>` for an enabled org, directly at `<root>/<repo>`, or under a clone root shows as cloned (the code root is only searched in the enabled orgs' folders), and a repo whose folder is gone stops showing as cloned; a failed scan leaves the list as it was, a click on Rescan says where it looked, how many git folders and repos it found and why any were missed (git's own error, repos on disk that are not in the list, non-GitHub remotes, never with credentials), and a clone whose remote is on a host that is not recognisably GitHub (an SSH key alias such as `work-key`) is accepted when its `owner/name` is a repo the app lists, and a clone is found whatever account name leads the remote (`me@example.com@github.com:o/r`), even when a git `insteadOf` rewrite or an SSH host alias (`github-work`) hides github.com from `git remote -v`. | gate: src/lib/repos/ReposRescan.test.ts | serves: W3
- W16 [approved, must] The Worktrees view looks for worktrees when it opens and on a Rescan folders click: every clone is asked for its linked worktrees, ones made outside the app are recorded once (linked to a PR by the app's own branch name, or by branch name and commit together), ones gone from disk are dropped, and a worktree the app did not make is listed but never offered for removal or cleanup. | gate: src-tauri/src/git/reconcile_tests.rs | serves: W5

## U · UI
- U1 [approved, must] Inbox view with Needs me, Pinned, Waiting and Done sections, reason chips and keyboard navigation. | gate: review
- U2 [approved, aim] PR detail pane with "changed since you last looked".
- U3 [approved, must] The shell has a left rail, list, detail slot and no status bar (sync state is the title bar pill; rate limit and errors are on the GitHub status screen). | gate: review
- U4 [approved, must] The inbox list is virtualized and renders 200+ PRs smoothly. | gate: review
- U5 [approved, must] A central keymap handles `j/k`, `Enter`, `/`, `g i` and `Cmd/Ctrl+K`, with a help overlay listing them. | gate: src/lib/keyboard/keymap.test.ts
- U6 [approved, must] At inbox zero the Needs me section shows an empty state. | gate: review
- U7 [approved, must] First run walks through gh check, org pick, clone folders (scan and match to repos) and first sync progress. | gate: review
- U8 [approved, must] A resurfaced PR shows the marker "back: new activity"; done, snooze and pin show an undo toast. | gate: review | serves: I3
- U9 [approved, must] The detail pane shows overview, activity timeline, review threads, checks and the files-changed list. | gate: review
- U10 [approved, must] The reviewers panel lists users, teams and bots with review states. | gate: review | serves: U9
- U11 [approved, must] "Changed since you last looked" uses `last_viewed_at` and `last_viewed_sha`, updated when the pane is focused. | gate: src/lib/stores/viewed.test.ts
- U12 [approved, must] Open-in-browser deep links exist for a PR, a thread and a check. | gate: review | serves: U9
- U13 [approved, must] A worktree manager view lists worktrees, with remove behind confirmation. | gate: review | serves: W2
- U14 [approved, must] Search takes chips for repo, org, label, author, reason, age and stale; filters can be saved. | gate: src/lib/stores/query.test.ts
- U15 [approved, aim] Workspaces support create, edit and delete; repos can be muted and orgs toggled. | gate: review
- U16 [approved, must] A command palette jumps to a PR and runs actions on it. | gate: review
- U17 [approved, must] A settings UI edits every D3 setting plus editor and terminal, and shows gh status and rate limit. | gate: review | serves: D3
- U18 [approved, must] Changed settings take effect without restart where reasonable. | gate: review | serves: U17
- U19 [approved, must] Offline, error and rate-limited states are shown per DESIGN.md, always over cached data. | gate: review | serves: R4
- U20 [approved, must] Styling comes from CSS-variable tokens in `design/tokens.css`; no logic that belongs in Rust lives in Svelte. | gate: review
- U21 [approved, aim] Users select Needs-me PRs for a focused queue, navigate the session, and see a local summary when finished. | gate: review
- U22 [approved, aim] Detail shows cached parent and child PR context when branch data identifies a stack, with navigation between related PRs. | gate: review
- U23 [approved, must] Keys `e`, `s`, `p`, `o`, `w` run row actions on focus; `x` toggles multi-select; `e` on selection marks all done. | gate: src/lib/keyboard/keymap.test.ts | serves: U5
- U24 [approved, must] `g w` opens Waiting; `[ ]` cycles tabs; `⌘Z` undoes last disposition; `?` opens help; `g 1–9` switches workspace. | gate: src/lib/keyboard/keymap.test.ts | serves: U5
- U25 [approved, must] Done, snooze and pin show a 6 s undo toast; activating undo restores the prior disposition atomically. | gate: review | serves: U8
- U26 [approved, must] `/` opens search with filter chips; active chips render as removable pills above the inbox list. | gate: src/lib/stores/query.test.ts | serves: U14
- U27 [approved, must] The active chip set can be saved by name and re-applied from the sidebar; saves and deletes persist to `saved_filter`. | gate: src/lib/stores/query.test.ts | serves: U14
- U28 [approved, must] The Worktree Manager lists all recorded worktrees; removing one needs confirmation and a clean dirty-status check. | gate: review | serves: U13, W2
- U29 [approved, aim] Merged or closed PRs with a live worktree show a "clean up?" suggestion; the user confirms before removal. | gate: review | serves: W6
- U30 [approved, must] `⌘K`/`Ctrl+K` opens a command palette; typing filters PRs; Enter opens; a second mode runs inbox actions on the selected PR. | gate: review | serves: U16
- U31 [approved, aim] The Workspaces view lets users create, rename and delete named workspaces; selecting one scopes the inbox. | gate: review | serves: U15
- U32 [approved, aim] Within a workspace, repos can be muted and orgs toggled; muted repos persist in `repo.is_muted` and are excluded from `v_inbox`. | gate: review | serves: U15
- U33 [approved, must] Title bar displays sync states; banners appear only when blocked; per-org SAML 403 links to browser SSO authorization. | gate: review | serves: U19
- U34 [approved, aim] Settings offers System, Forced Light, and Forced Dark themes, updating `data-theme` immediately without restart. | gate: src/lib/theme.test.ts | serves: U18
- U35 [approved, aim] Settings includes a "Test" button for editor and terminal commands to verify execution in the local environment. | gate: review | serves: U17
- U37 [approved, must] Each inbox row shows how many new events there are since the user last viewed the PR. | gate: review
- U38 [approved, must] Each Needs-me row shows its one-line reason explanation beside the reason chip. | gate: review
- U39 [approved, must] The command palette filters PRs by repo, org, label and author, not only by title. | gate: review
- U40 [approved, must] The layout stays usable down to a 900 px wide window. | gate: review
- U41 [approved, must] Inbox errors name the cause in plain words (offline, rate limited, gh not signed in); error codes go to the log only. | gate: review
- U42 [approved, must] Muting a repo happens in the Workspaces view; the inbox shows no mute panel and no mute error until a mute fails. | gate: review
- U45 [approved, must] Snooze offers 1 hour, 4 hours, tomorrow (08:00 local) and a custom date and time. | gate: review
- U46 [approved, aim] A time-boxed review session: the user picks a time budget (15, 30, 60 or 90 minutes, or a custom number) and the app picks the Needs-me PRs that fit it, then runs the focused review session (U21) over them. | gate: review | serves: U21
- U47 [approved, must] The session planner estimates minutes per PR from its reason and effective size (generated files count a tenth), scores its value from urgency, waiting time, direct request, re-review, pin, stale and CI state, and maximises total value within 85% of the budget with one minute of overhead per PR; the highest-value PR is always included when it fits the full budget, and a PR too big for the budget is reported with its estimate, never skipped silently. | gate: src-tauri/src/inbox/session_plan_tests.rs | serves: U46
- U48 [approved, must] The planner never offers the user's own PRs that need fixing (changes requested, CI failing, merge conflict, unresolved threads), drafts, or PRs that are snoozed or done. | gate: src-tauri/src/inbox/session_plan_tests.rs | serves: U46
- U49 [approved, aim] A session with something to review opens on the plan screen, with the checklist one click away. Before it starts, the plan lists each pick with its estimate and why it was chosen, the total against the budget, and lets the user remove a PR, add one that was left out, change the budget and plan again. | gate: src/lib/inbox/ReviewSessionPlan.test.ts | serves: U46
- U50 [approved, aim] During a timed session a timer shows elapsed against the budget; when time is up a soft nudge appears and the session carries on; the summary shows actual minutes per PR. | gate: src/lib/inbox/ReviewSessionTimer.test.ts | serves: U46, D10
- U51 [approved, aim] Every PR that needs review shows its estimated review time (the U47 estimate: about 13 min, or about 1.5 h) beside its age in the list and as "Review time" in the detail facts; PRs that are not review work show none. | gate: src/lib/inbox/rowMeta.test.ts, src-tauri/src/commands/session_plan_command_tests.rs | serves: U47
- U52 [approved, aim] A review session follows what happens to its PR: Done (the session button, the detail pane or the key) marks the PR done in the inbox, and done or snooze on the current PR moves the session to the next one; the summary keeps naming each PR as it was when the session started, even after it left the Needs-me list. | gate: src/lib/inbox/ReviewSessionDone.test.ts | serves: U50
- U53 [approved, must] An empty page says what it is for, why nothing is there and how to fill it, with a button where one step does it: the inbox (no org on, not synced yet, or hidden by a filter), Pinned, Waiting, Done, Repos, Worktrees, Workspaces and the org list. | gate: src/lib/shell/orgNav.test.ts | serves: U6
- U54 [approved, must] A click on an org in the sidebar narrows the inbox to that org through its `org:` filter (visible as a pill, removed by a second click) and shows the inbox; each org shows how many of its PRs need me, and the inbox counts follow the filter. | gate: src/lib/shell/orgNav.test.ts | serves: U14
- U55 [approved, must] Leaving Settings with unsaved changes, by any route, asks to save, discard or keep editing; a save that is refused keeps the page up. Settings that apply at once never ask. | gate: src/lib/shell/settingsLeave.test.ts | serves: U17
- U56 [approved, must] Repos can be shown as all, cloned, not cloned or contributed to, and sorted by name, last push or open PRs; worktrees as all, contributed to, of a merged or closed PR or made by me, and sorted by recently added, repo or branch. The choices are remembered. The Activity tab lists newest first.
- U57 [approved, must] Snoozed in the sidebar lists the snoozed PRs with their count, each can be brought back at once, and they show nowhere else. An account whose orgs could not be read says so, with why, in Settings and on Repos. One repo is cloned once at a time.
- U58 [approved, must] Review changes (button, or `r`) fills the window with a PR's changes: a file tree, and per file the lines, unified or side by side, coloured, whitespace changes hidden on request, unchanged parts folded, with keys for the next file and the next change. The changes are read from the local clone, the one exception to R4: opening fetches the PR only when it moved, writes no branch, index or working tree, and works without a network once fetched. A repo without a clone offers to clone it. | gate: src-tauri/src/git/review_tests.rs | serves: G1
- U59 [approved, must] A file can be marked viewed, kept on this machine only; it is unviewed again only when its content changes. | gate: src-tauri/src/commands/review_tests.rs | serves: U58
- U60 [approved, must] The review view can show only what changed since my last review, the newer of my last submitted GitHub review and the version I marked reviewed here, also after a force push. What a rebase brought in from the base branch is left out; where git cannot tell, the view says so. | gate: src-tauri/src/git/review_tests.rs | serves: U58
- U61 [approved, must] A changed image is compared side by side, as an onion overlay, with a swipe, or by its differing pixels with a tolerance. | gate: src/lib/review/ReviewView.test.ts | serves: U58
- U62 [approved, must] In the review view I can comment on a line, on several lines (drag over the line numbers, or shift-click) and on a whole file. Comments wait on this machine, survive closing the view and move along when the PR changes; one whose lines are gone says so and is not sent until I place it on the file or delete it. Only lines GitHub takes comments on offer it. | gate: src-tauri/src/commands/review_draft_tests.rs | serves: G1
- U63 [approved, must] Finish review sends the waiting comments and a summary as one review: comment, approve or request changes. My own PR can only be commented on. If commits arrived meanwhile it says so before sending. Or I only mark the PR reviewed here, which sends nothing. | gate: src/lib/review/ReviewView.test.ts | serves: U62
- U64 [approved, must] On an image I can mark an area of the old or the new version and comment on it. GitHub has no such comment, so it is sent as a comment on the file that names the area in words; Octoloco draws the area again when it reads one. | gate: src-tauri/src/commands/review_draft_tests.rs | serves: U61, U62
- U65 [approved, must] Review threads already on GitHub show in the review view at their lines, with a link to them there. | gate: src/lib/review/ReviewView.test.ts | serves: U62
- U66 [approved, must] In a comment on lines of the new version I can suggest a change: the lines are put in the comment to edit, in GitHub's own suggestion format, so the author can apply it there. Suggestions show as a small diff. One whose lines changed since is not sent until I place it on the file or delete it, and it says so where GitHub cannot apply one. | gate: src/lib/review/suggest.test.ts | serves: U62
- U67 [approved, must] A review session opens each PR in the review view (a checkbox turns that off). There it shows the place in the queue and the clock; sending a review marks the PR done and opens the next one, Done and Skip do so without sending, and after the last PR the session ends. | gate: src/lib/inbox/ReviewSessionDone.test.ts | serves: U46, U63
- U68 [approved, must] In the review view I can answer a review thread on GitHub, with my review or at once, and resolve or reopen it; the Review threads tab of the detail pane answers at once and resolves too, without a clone. An answer is sent once at most, and one that could not be sent keeps its words. | gate: src-tauri/src/gh/review_write_tests.rs | serves: U65, R5
- U69 [approved, aim] Comments I write often are saved on this machine and put in a comment from a list. | gate: src/lib/review/ReviewView.test.ts | serves: U62
- U70 [approved, must] A comment can be kept as a private note on its lines. A note is never sent, moves along with its lines like a comment, and can be made a comment later. | gate: src-tauri/src/commands/review_draft_tests.rs | serves: U62
- U71 [approved, aim] The review view can list files in a suggested reading order: what the change is about first, the folder with the most changes leading, then tests, docs, and generated files and lockfiles folded. | gate: src-tauri/src/git/reading.rs | serves: U58
- U72 [approved, aim] Blocks of three lines or more that a PR only moved, also to another file, are marked on both ends with the way to the other, and tell when only their spacing changed. | gate: src-tauri/src/git/moved_tests.rs | serves: U58
- U73 [approved, must] What failing checks say about a line shows at that line in the review view, with a count per file and a key for the next one; messages on files the PR does not change are listed apart. Ignored checks (S25) and other commits are left out, and the last answer is kept for when GitHub cannot be reached. | gate: src-tauri/src/gh/annotations.rs | serves: U58
- U74 [approved, must] From the review view I can find a name or any text in the whole repo at the PR's head, definitions first, and read any file there, next to the changes and without checking anything out. Ctrl or Cmd and a click on a name in the changes finds it. | gate: src-tauri/src/git/find.rs | serves: U58
- U75 [approved, must] On my own PR the review view lists the feedback as a checklist, also on files the PR no longer changes; ticks stay on this machine. A suggested change can be put into the PR's worktree, where its lines are now or not at all, and a file opened there in my editor at the line. The clone itself is never changed (W1), and nothing is committed, pushed or sent: I do that. | gate: src-tauri/src/commands/fix_tests.rs | serves: U58, W1
- U76 [approved, aim] A PR in a stack (U22) shows the whole stack in the review view, lowest first, with what I reviewed already; keys go to the PR below and above, and after a review the next one is offered. Each PR shows only its own changes and keeps its own review. | gate: src-tauri/src/commands/stack.rs | serves: U58, U22
- U77 [approved, aim] A repo's branch map (from its row on Repos) shows my open PRs and the clone's branches along the default branch: what builds on what, how far ahead and behind each is, what needs me, conflicts or fails, and where it is checked out. It shows what is stored at once and fetches in the background into refs of its own; it never changes a branch or a working tree (W1). Without a clone it shows the PRs and stacks only. Branches that are in the default branch already are counted, not listed. | gate: src-tauri/src/commands/repo_map_tests.rs | serves: U22, U56, W1
- U78 [approved, must] What people wrote about a PR as a whole, review summaries and general comments, is read by the sync in full and shown oldest first in the detail pane (Conversation) and in the review view, also offline. Markdown is drawn as text, never as HTML, and nothing in it is loaded from elsewhere. When GitHub has older comments or threads than were read, that is said. | gate: src-tauri/src/sync/detail_tests.rs | serves: U58, R4
- U79 [approved, must] The review view shows the PR's description, before the first file when nothing of the PR was read yet, and at a key at any time. | gate: src/lib/review/ReviewView.test.ts | serves: U58
- U80 [approved, must] I can write a general comment on a PR from the Conversation tab and from the review view's description page, and on my own open PR ask a person who reviewed it to look again from the Reviewers panel, which keeps everyone else's request. Each goes out at once, once at most, and a comment that could not be sent keeps its words. | gate: src-tauri/src/gh/review_write_tests.rs | serves: R5, U78
- U81 [approved, aim] What others wrote since I last read it is marked new: in the conversation and in review threads, in the detail pane and in the review view. It counts from when I first looked at the PR; opening the tab, the page or the file it is in marks it read. Kept on this machine only. | gate: src-tauri/src/commands/review_draft_tests.rs | serves: U78, U11
- U82 [approved, must] An assistant of the user's choice can give a PR a first read: `octoloco mcp` is a Model Context Protocol server over stdin and stdout through which it lists and reads stored PRs, their code and the repo at the PR's head, and stages review comments on this machine. It is off until switched on in Settings, and checks that switch at every call. A staged comment names who wrote it and is in no review until the user adds, edits or keeps it; the assistant can take back only what is not checked yet. It never sees private notes, unsent comments or the unsent summary, does not count as the user having looked, never creates or migrates the database, and has no way to write to GitHub. | gate: src-tauri/src/mcp/tools_tests.rs | serves: R5, U62

## H · gh integration
- H1 [approved, must] A `GhClient` trait has a real implementation that spawns `gh` and a fixture implementation that reads recorded JSON. | gate: src-tauri/src/gh/client_tests.rs
- H2 [approved, must] Errors are a typed enum: GhMissing, NotAuthenticated, RateLimited{reset}, Network, GraphQl and Parse. | gate: src-tauri/src/gh/error_tests.rs | serves: H1
- H3 [approved, must] A `check_gh` command reports installed, authenticated, user, scopes (incl. `read:org`) and rate limits. | gate: src-tauri/src/gh/check_tests.rs
- H4 [approved, must] Rate limit samples are written to `rate_limit_log` each sync cycle. | gate: src-tauri/src/gh/rate_limit_tests.rs | serves: S3
- H5 [approved, must] My teams are fetched via `gh api user/teams`, cached in `my_team`, and refreshed on startup and daily. | gate: src-tauri/src/gh/teams_tests.rs
- H6 [approved, must] Teams are stored and read per account (`my_team.account_login`), fetched with each account's own token before a sync run at most once a day, so a team review request counts as mine only for an account that belongs to the team. | gate: src-tauri/src/commands/teams.rs | serves: H5
- H6 [approved, must] Fixtures are sanitized recordings of real GraphQL responses; `tests/fixtures/README.md` documents how to record them. | gate: review

## N · Native shell and operations
- N1 [approved, must] A tray icon shows the Needs-me count badge and a compact popover list. | gate: review
- N2 [approved, aim] Native notifications for new NEEDS_ME items are deduplicated, rate-limited and optional. | gate: src-tauri/src/commands/notify_tests.rs
- N3 [approved, must] Structured logs go to a file and never contain tokens or the full `gh` env. | gate: src-tauri/src/commands/logging_tests.rs | serves: R3
- N4 [approved, must] A retention job deletes old merged/closed PRs and orphaned pr_local_state. | serves: D7 | gate: review
- N5 [approved, must] Linux packages build as AppImage and deb. | gate: review
- N6 [approved, aim] A clean install reaches a working inbox after onboarding; a 24h soak shows no leaks or rate-limit exhaustion. | gate: review
- N7 [approved, aim] Indexes and query plans keep list queries fast at 200+ PRs. | gate: review
- N8 [retired, aim] Should auto-update be built in v1, or deferred until after Linux packaging? Answered by N17, planned for v0.5.
- N9 [approved, must] A tray popover window shows the Needs-me count and the top five Needs-me items. | gate: review
- N10 [approved, aim] Native notifications fire for new NEEDS_ME items; opt-in by default, rate-limited and deduplicated; configured in Settings. | gate: src-tauri/src/commands/notify_tests.rs | serves: N2
- N11 [approved, must] A daily retention job deletes PRs closed/merged over `retention_days` (default 30) and orphaned `pr_local_state`; `retention_days` is a persisted setting. | gate: src-tauri/src/commands/retention_tests.rs | serves: N4, D7
- N12 [approved, aim] `inbox_list` and `inbox_counts` run under 20 ms at 500 PRs; proven by index and `EXPLAIN QUERY PLAN` tests. | gate: src-tauri/src/db/perf_tests.rs | serves: N7
- N13 [approved, aim] A clean Linux install reaches a working inbox after onboarding; a 24-hour soak shows no leaks or rate-limit exhaustion. | gate: review | serves: N6
- N14 [approved, aim] Notifications support sound alerts, reason-based filters, quiet hours, and quick actions; configured in Settings. | gate: src-tauri/src/commands/notify_tests.rs | serves: N2
- N15 [approved, aim] macOS packages build as signed DMG; menu bar icon uses native template tinting; Dock shows unread count. | gate: review | serves: K6
- N16 [approved, aim] Windows packages build as MSI; taskbar icon displays overlay badges for Needs-me count. | gate: review | serves: K6
- N17 [approved, aim] Auto-update checks on startup for signed release assets and presents an in-app prompt to restart. | gate: review | serves: N8
- N18 [approved, aim] Typed commands read and write the native-notifications on/off setting, which defaults to off. | gate: src-tauri/src/commands/notify_tests.rs
- N19 [approved, aim] Typed commands store and read the notification reason filters and the quiet-hours policy. | gate: src-tauri/src/commands/notify_quiet.rs
- N20 [approved, aim] The notifier applies the stored quiet hours and reason filters before it raises a native notification. | gate: src-tauri/src/commands/notify_tests.rs
- N21 [approved, aim] Settings shows controls for the notifications toggle, sound alerts, reason filters and quiet hours. | gate: review
- N22 [approved, aim] Settings shows an opt-in notifications toggle, off by default, that calls the typed setting command. | gate: review

## V · Verification tracking (Pullboard internal)
- V4 [retired] Bounded verification retry policy used by Pullboard review infrastructure; retired when the policy moved to the runner.
- V8 [retired] Verification retry cap used by Pullboard review infrastructure; retired when the policy moved to the runner.

## C · Source-move tracking (Pullboard internal)
- C7 [retired] Source-move commit marker used by Pullboard merge infrastructure; retired when the merge protocol changed.

## RG · Rigor proposals
- RI103651 [wont, aim] Submit detects a moved main and brings the candidate onto the accepted trunk before running the required proof. Evidence: coordinator merge-main instructions in shouts #1536, #1633, #1634. No mechanism is enforced until the person approves it. Source: rigor-auto:%7B%22version%22%3A1%2C%22unproved%22%3Atrue%2C%22key%22%3A%22instruction%3Amerge-main%22%2C%22evidence%22%3A%7B%22items%22%3A%5B%5D%2C%22occurrences%22%3A3%2C%22neverAgain%22%3Afalse%2C%22events%22%3A%5B9962%2C10361%2C10365%5D%7D%7D | gate: review
- RG111881 [retired, aim] Review how to prevent repeated row:N10 rejects (pullboard internal). | gate: review
