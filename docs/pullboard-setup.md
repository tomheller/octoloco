# Pullboard setup for Octoloco

Based on the Pullboard README (https://github.com/pullboard-dev/pullboard). Pullboard is pre-1.0
(0.9.x), so verify each command with `--help` and run `pullboard spec check` after editing SPEC.md.
Note: the README calls the house-rules file `PRACTICE.md` (not DOCTRINE.md).

## 1. Install and init (run on your machine, in `octoloco/`)
```
node --version                # needs >= 22.13
npm i -g pullboard
git init -b main              # if the repo is not initialised yet
git add -A && git commit -m "docs: initial design docs"
pullboard init                # creates pullboard.json, SPEC.md, PRACTICE.md, AGENTS.md, .githooks/, board
chmod +x scripts/gate.sh
# merge the sections below into the generated files, then:
pullboard spec check
git add -A && git commit -m "chore: set up pullboard"
```
Tip: `pullboard tour` runs a 30-second demo on a throwaway repo if you want to see the loop first.

## 2. `pullboard.json` (merge `gate` and `lanes`; keep whatever else `init` generated)
```json
{
  "gate": "scripts/gate.sh",
  "lanes": {
    "app":   { "owns": ["src-tauri/src/lib.rs", "src-tauri/src/main.rs", "src-tauri/src/commands/", "src-tauri/src/events.rs", "src-tauri/tauri.conf.json", "src-tauri/Cargo.toml", "package.json", ".github/", "scripts/"], "specs": ["R"] },
    "data":  { "owns": ["src-tauri/src/db/", "src-tauri/src/settings.rs", "src-tauri/migrations/"], "specs": ["D"] },
    "gh":    { "owns": ["src-tauri/src/gh/", "src-tauri/tests/fixtures/"], "specs": ["R", "S"] },
    "sync":  { "owns": ["src-tauri/src/sync/"], "specs": ["S"] },
    "inbox": { "owns": ["src-tauri/src/inbox/"], "specs": ["I"] },
    "git":   { "owns": ["src-tauri/src/git/"], "specs": ["W"] },
    "web":   { "owns": ["src/"], "specs": ["U"] },
    "review": { "owns": [] }
  }
}
```
Adjust paths if the scaffold differs (Phase 0 decides the exact layout).

## 3. `scripts/gate.sh`
Tolerant of the pre-scaffold state so Phase 0 can pass the gate. Also saved as `scripts/gate.sh`.
```bash
#!/usr/bin/env bash
set -euo pipefail
if [ -f src-tauri/Cargo.toml ]; then
  (cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test)
fi
if [ -f package.json ]; then
  pnpm -s run --if-present check
  pnpm -s run --if-present test
fi
```

## 4. `SPEC.md` rows (rows start as `draft`; approve the ones you agree with)
Format per README: `- ID [status, priority] text | gate: path | serves: ID`. Only `approved` rows are the contract.
Add these sections (adjust IDs if `init` already created G/etc.):
```
## R · Hard rules
- R1 [draft, must] The app never changes GitHub state: only allow-listed read operations run, and mutations or non-GET `gh api` calls are rejected. | gate: src-tauri/src/gh/allowlist.rs
- R2 [draft, must] `gh` and `git` are spawned with argument arrays, never through a shell string. | gate: src-tauri/src/gh/runner.rs
- R3 [draft, must] Tokens and credentials are never logged or read directly; all auth goes through `gh`.
- R4 [draft, must] The UI renders from SQLite only; `gh`/network work happens in background tasks.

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
- I3 [draft, must] A done PR resurfaces on relevant activity by someone else after the handled watermark; snoozed PRs also resurface when the timer ends. | gate: src-tauri/src/inbox/resurface_tests.rs

## W · Worktrees
- W1 [draft, must] The main clone's working tree is never modified; worktrees are created under the configurable central root (default ~/worktrees). | gate: src-tauri/src/git/worktree_tests.rs
- W2 [draft, must] A worktree is never removed without confirmation and a clean-status check.

## U · UI
- U1 [draft, must] Inbox view with Needs me / Pinned / Waiting / Done sections, reason chips, and keyboard navigation (j/k, Enter, e, s, p, o, w, /, Cmd/Ctrl+K).
- U2 [draft, aim] PR detail pane with "changed since you last looked".
```

## 5. `PRACTICE.md` additions (house rules)
- Read-only against GitHub, always. Any new `gh` call must be added to the allow-list with a test.
- Rust: `cargo fmt`, `cargo clippy -D warnings`, no `unwrap()` outside tests, errors via a typed enum.
- Every behavior in the inbox engine has a table-driven test; no logic in Svelte components that belongs in Rust.
- IPC types are generated (tauri-specta); never hand-write duplicates.
- Fixtures are sanitized; never commit tokens or private repo content.
- Small commits citing spec rows, e.g. `feat(gh): allowlist [R1]`.
- Do not use `--no-verify`.

## 6. Initial items (Phases 0-4 from docs/implementation-plan.md)
Flags per README: `pullboard add <lane> "<title>" --specs <IDs> --criterion "<text>"`. Check
`pullboard add --help` for how to declare dependencies, then order them as listed.
```bash
pullboard add app   "Phase 0: scaffold Tauri 2 + Svelte 5 + TS, CI, tauri-specta ping" --specs R4 \
  --criterion "pnpm tauri dev opens a window, the ping command round-trips with generated TS types, CI and scripts/gate.sh are green"
pullboard add data  "Phase 1: SQLite layer, migrations from docs/schema.sql, settings" --specs D1,D2,D3 \
  --criterion "migrations apply idempotently on a fresh and an existing DB; re-sync test proves pr_local_state is untouched; v_inbox takes me as a parameter and excludes muted bots"
pullboard add gh    "Phase 2a: GhClient trait, runner and read-only allowlist" --specs R1,R2,R3 \
  --criterion "allowlist rejects mutations and non-GET gh api calls (tested); gh spawned with arg arrays only; fixture client implements the trait"
pullboard add gh    "Phase 2b: gh auth/scopes check, rate-limit sampling, my_teams" --specs S3 \
  --criterion "check_gh reports installed/authenticated/user/scopes (read:org) and rate limits; my_team cached; errors use the typed taxonomy"
pullboard add sync  "Phase 3: discovery sync (Tier 1) with scheduler" --specs S1 \
  --criterion "per-org GraphQL search queries upsert repos, PRs, participants (incl. team requests); incremental second run; single-flight scheduler with back-off; progress events emitted"
pullboard add sync  "Phase 4a: detail sync (Tier 2) and event normalization" --specs S2 \
  --criterion "reviews, threads, comments, checks and pr_event rows (with actor_is_bot) populated only for changed PRs; fixtures round-trip in tests"
pullboard add sync  "Phase 4b: closure sweep (Tier 3)" --specs S4 \
  --criterion "PRs missing from discovery are fetched by id and marked merged/closed in the DB"
pullboard add inbox "Phase 5: derive() engine and inbox queries" --specs I1,I2 \
  --criterion "table-driven tests cover every reason code and priority conflict; team requests and bot activity handled; inbox_list/inbox_counts return correct buckets on fixtures"
```
Later phases (6-11): file them after the first batch lands, using `pullboard prompt decompose`
so the decomposing agent can split them against the spec.

## 7. Running it
- Open Claude Code in the repo; the session hook runs `pullboard resume` and the `pullboard-run`
  skill makes that session the coordinator (per the README).
- Builder loop: `pullboard worktree <lane>` -> `pullboard next` -> build + commit with spec
  citations -> `pullboard check` -> `pullboard submit <id>`.
- Verifier: `pullboard worktree review` -> `pullboard next --verify` -> `pullboard verify <id> accept|reject`.
- `pullboard view` opens the local dashboard.
- First goal: land Phases 0-2 and judge whether the overhead pays off. If not, fall back to
  plain Claude Code + docs/implementation-plan.md.

## 8. Caveats
- Verify flags/formats against `--help` and the repo's `docs/lifecycle.md` and `docs/api.md`.
- Hooks can be bypassed with `--no-verify`; lanes and the verifier are guardrails, not security.
- Lane `owns` paths must match the real scaffold; edit `pullboard.json` after Phase 0.
- Phase 0 touches many lanes' files at once (Cargo.toml, package.json, lib.rs). Keep it in the `app` lane
  and let it create empty module folders so other lanes have a place to land.
