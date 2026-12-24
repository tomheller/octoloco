# Octoloco: implementation plan (for the coding agent)

Read first: `docs/schema.sql`, `docs/sync-design.md`, `docs/ux-design-prompt.md`.

## 0. Product summary
Local-first desktop app that gets one developer to **inbox zero on GitHub PRs**. Read-only against
GitHub, all data via the `gh` CLI, cached in local SQLite. Tauri 2 runtime, Svelte 5 frontend.

## Hard rules (never violate)
1. **Read-only against GitHub** (since SPEC R5: except a review the user submits, on its own path). Never run a `gh` command or GraphQL mutation that changes remote state. Allow-list read operations in one place (`gh/allowlist.rs`) and reject anything else, including `gh api -X POST/PUT/PATCH/DELETE` and any `mutation`.
2. **No shell strings.** Spawn `gh` and `git` with argument arrays (`tokio::process::Command`), never via `sh -c`.
3. **Never log tokens** or full `gh` env. Do not read `gh`'s token directly; always go through `gh`.
4. **Local git safety:** never touch the main clone's working tree; never remove a worktree without explicit user confirmation and a clean-status check.
5. **Remote data and local state stay in separate tables.** Sync must never overwrite `pr_local_state`.
6. UI renders from SQLite only. Network/`gh` work happens in background Rust tasks.

## Stack and decisions
- **Tauri 2**, Rust stable. **Svelte 5 (runes) + TypeScript + Vite** as an SPA (no SSR, no SvelteKit routing needed; use a small client-side router or simple view state).
- **SQLite** via `rusqlite` (bundled) with WAL, one writer connection behind a dedicated thread/mutex plus a small read pool (`r2d2_sqlite`). Migrations via `rusqlite_migration`; migration 0001 = `docs/schema.sql` (strip PRAGMAs into connection setup).
- **Async:** `tokio`. Process spawning with `tokio::process`.
- **Serialization:** `serde`, `serde_json`. **Typed IPC:** `tauri-specta` (or `ts-rs`) to generate TS types/commands so the frontend never hand-writes types.
- **gh abstraction:** `trait GhClient` with a real implementation (spawns `gh`) and a fixture implementation (reads recorded JSON) for tests.
- **git:** spawn the `git` CLI (not libgit2) for clone mapping and worktrees.
- **Frontend:** plain Svelte stores/runes for state, a virtualized list (e.g. `@tanstack/svelte-virtual` or a small custom one), CSS variables for design tokens, no heavy UI framework. Lucide icons.
- **Plugins:** `tauri-plugin-notification`, `tauri-plugin-opener` (open URLs/paths), `tauri-plugin-global-shortcut` (optional), tray via Tauri 2 tray API, `tauri-plugin-window-state`.
- **Quality:** `cargo clippy -D warnings`, `cargo fmt`, `eslint`, `prettier`, `svelte-check`, `vitest`, GitHub Actions CI (Linux first; macOS/Windows later).

## Repo layout
```
octoloco/
  docs/                      # design docs (existing)
  src-tauri/
    src/
      main.rs
      lib.rs                 # app setup, state, command registration
      db/                    # connection, migrations, queries, models
      gh/                    # client trait, runner, graphql queries, parsing, allowlist, rate_limit
      sync/                  # scheduler, tier1 discovery, tier2 detail, tier3 sweep, upsert
      inbox/                 # derive() engine, reasons, resurface helpers
      git/                   # clone scan, worktree ops
      commands/              # #[tauri::command] handlers grouped by area
      settings.rs
      events.rs              # event names + payload types
    migrations/0001_init.sql
    tests/fixtures/gh/       # recorded GraphQL responses (sanitized)
  src/
    lib/{api,stores,components,views,keyboard,tokens.css}
    App.svelte main.ts
```

## Phases
Each phase ends green (`cargo test`, `cargo clippy`, `pnpm check`, `pnpm test`) and is independently demoable. Commit per phase; keep PRs small.

### Phase 0: Scaffold and tooling
- `pnpm create tauri-app` (Svelte + TS), pin versions, set app id/name "Octoloco".
- Add CI, lint/format configs, `justfile` or npm scripts (`dev`, `check`, `test`).
- Add tauri-specta wiring and a trivial `ping` command round-trip.
- **Done when:** `pnpm tauri dev` opens a window, `ping` works, CI green.

### Phase 1: Database layer
- App data dir via Tauri path API; open DB with WAL, `foreign_keys=ON`, busy timeout.
- Migration runner; migration 0001 from `docs/schema.sql`.
- Typed query modules (repos, PRs, local state, settings) with unit tests on an in-memory DB.
- Settings get/set with defaults (`stale_days=7`, `sync_interval_s=120`, `worktree_root=~/worktrees`, `worktree_layout`, `muted_bots=[]`).
- Fix known schema TODOs: replace `v_inbox`'s `SELECT login FROM account LIMIT 1` with a `my_login` setting/param (use a query function that binds `me`, or a one-row `me` table joined in the view); exclude events from `muted_bots`.
- **Done when:** migrations apply idempotently; tests cover upsert + local-state preservation across a re-sync.

### Phase 2: gh integration
- `GhClient` trait + real impl: `auth_status()`, `viewer()`, `graphql(query, vars)`, `rate_limit()`.
- Allow-list enforcement (Hard rule 1) with tests that mutations/non-GET are rejected.
- Error taxonomy: GhMissing, NotAuthenticated, RateLimited{reset}, Network, GraphQl(errors), Parse.
- Record sanitized fixtures from the user's real orgs (manual step; document how in `tests/fixtures/README.md`).
- Rate-limit sampling into `rate_limit_log`.
- Team membership: `my_teams()` (`gh api user/teams`), cached in `my_team`.
- **Done when:** `check_gh` command reports installed/authenticated/user/scopes (needs `read:org`) and rate limits; fixture client passes parse tests.

### Phase 3: Discovery sync (Tier 1)
- Org discovery from the viewer's orgs; user selects enabled orgs (stored in `org.enabled`).
- Per-org GraphQL `search(type: ISSUE)` queries from `sync-design.md` section 1: involves:@me, review-requested:@me, author:@me. Paginate.
- Upsert repos, PRs, participants (including team review requests), labels. Don't touch local state.
- Emit `sync://progress` and `sync://done` events; store `sync_state`.
- Scheduler: interval from settings, run on window focus, manual refresh command, single-flight (no overlapping syncs), exponential back-off when rate-limited.
- **Done when:** with real `gh`, the DB fills with open PRs for the selected orgs within a few seconds; second run is incremental.

### Phase 4: Detail sync (Tier 2) and events
- Batched GraphQL by node id: reviews, review threads (+ comments), PR comments, timeline items, check runs and statusCheckRollup, head sha.
- Trigger only when `remote_updated_at`/`head_sha` changed or the PR is opened.
- Normalize into `pr_event` (with `actor_is_bot`), `review`, `review_thread`, `comment`, `check_run`.
- Tier 3 closure sweep: PRs in DB as OPEN but missing from discovery -> fetch by id, update state.
- **Done when:** a PR's detail rows and event timeline match github.com for a sample of PRs (manual check) and fixtures round-trip in tests.

### Phase 5: Inbox derivation engine
- Pure `derive(input) -> Derived` implementing the rules in `sync-design.md` section 2 (reviewer, author, BOTH, team requests, stale, drafts).
- Heavy unit tests (table-driven) for every reason code and priority conflict; property test: derive is deterministic and never returns NEEDS_ME for a PR where I'm uninvolved.
- Recompute `pr_derived` after each sync transaction.
- Query commands: `inbox_list(filter)`, `inbox_counts()`.
- **Done when:** all reason codes covered by tests; `inbox_list` returns correct buckets on fixtures.

### Phase 6: Frontend shell and Inbox view
- Wait for / import the UX design (tokens, components). Until then: build against the design brief in `ux-design-prompt.md` with CSS-variable tokens so styling can be swapped.
- App shell: left rail, main list, detail pane slot, status bar (last synced, rate-limit, errors).
- Inbox list: sections (Needs me / Pinned / Waiting / Done), virtualized rows, reason chips, status dots.
- Keyboard layer: `j/k`, `Enter`, `/`, `g i`, `Cmd/Ctrl+K` stub. Central keymap module, discoverable help overlay.
- First-run onboarding: gh check -> pick orgs -> first sync progress.
- **Done when:** real data renders at 200+ PRs smoothly; keyboard navigation works; empty state shows at inbox zero.

### Phase 7: Done / snooze / pin / resurface
- Commands: `mark_done`, `snooze(until)`, `pin`, `unpin`, `undo`. Done sets `handled_until` = latest event time.
- `v_inbox` resurfacing (events by others, bots included, muted bots excluded; snooze expiry).
- Resurface marker ("back: new activity") and undo toast.
- Scheduler tick wakes expired snoozes without waiting for sync.
- **Done when:** integration tests simulate: mark done -> new comment arrives -> item returns; snooze expires -> returns; own activity does not resurface.

### Phase 8: PR detail pane
- Overview, activity timeline, review threads, checks, files-changed list (from `gh`/GraphQL `files`, no diff editor).
- Reviewers panel (users, teams, bots, states).
- "Changed since you last looked" using `last_viewed_at`/`last_viewed_sha`; update viewed state on focus.
- Open-in-browser deep links (PR, thread, check).
- **Done when:** detail matches GitHub for sample PRs; unread-since-view summary correct.

### Phase 9: Local git: clone mapping and worktrees
- Clone roots setting; scan, parse `git remote -v`, match to `repo.full_name`, set `repo.local_path`; "locate clone" action.
- `open_in_worktree(pr)`: fetch `pull/<n>/head` (or head branch), `git worktree add` into `worktree_root` using `worktree_layout`; record in `worktree`; return path. Then open in editor/terminal commands from settings.
- Worktree manager view; reconcile with `git worktree list --porcelain`; cleanup suggestions for merged/closed PRs with confirm and dirty-check.
- Integration tests against temp git repos (create a bare "remote", clone, simulate PR refs).
- **Done when:** worktree for a real PR is created, listed, and removed safely; dirty worktrees refuse removal without explicit override.

### Phase 10: Search, filters, workspaces, settings, palette
- Query model + chips (repo, org, label, author, reason, age, stale); saved filters.
- Workspaces CRUD, repo mute/ignore, org toggles.
- Command palette with PR jump + actions.
- Full settings UI (sync interval, stale days, worktree root/layout, editor/terminal, muted bots, gh status, rate-limit meter).
- **Done when:** all settings persist and take effect without restart where reasonable.

### Phase 11: Tray, notifications, hardening, packaging
- Tray icon with Needs-me count badge and compact popover list.
- Native notifications for new NEEDS_ME items (rate-limited, deduplicated, optional).
- Error/offline/rate-limited UX per the design; structured logging to a file (no secrets).
- Data retention job (merged/closed PRs older than N days, orphaned `pr_local_state`).
- Packaging for Linux first (AppImage/deb), then macOS/Windows; auto-update decision deferred.
- Performance pass: indexes, query plans, list virtualization, sync batching.
- **Done when:** clean install -> onboarding -> working inbox; 24h soak without leaks or rate-limit exhaustion.

## Testing strategy
- **Rust unit tests:** derive engine (table-driven), parsing (fixtures), allowlist, resurface logic, migrations.
- **Rust integration tests:** sync with fixture `GhClient` into temp DB; git operations on temp repos.
- **Frontend:** Vitest for stores/keymap; component tests for chips/rows; optional Playwright against `tauri dev` later.
- **Fixtures:** sanitized recorded GraphQL responses; never commit real tokens or private repo content.

## Definition of done (every phase)
Compiles with no warnings, tests added/updated and passing, no remote writes introduced, docs updated
(`docs/` and a short CHANGELOG entry), and the phase's "Done when" demonstrated.

## Suggested order for the first session
Phases 0-2, then stop and show: gh status screen with rate limits, DB created, migrations applied.

## Open items to settle during implementation
- Exact GraphQL field selection and point cost per query (measure with `rateLimit { cost }`).
- Multi-account support (`me` handling) is deferred; design `me` as a parameter now.
- Retention window for merged/closed PRs.
- Auth scopes needed: `repo` (private repos), `read:org` (teams).
