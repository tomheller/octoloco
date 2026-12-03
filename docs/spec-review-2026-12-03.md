# Spec review: Octoloco, 2026-12-03

Read as the client. The ask is `docs/ux-design-prompt.md`, `docs/implementation-plan.md` and the design canvas
(`design/canvas`, `DESIGN.md`). The spec is `SPEC.md` (131 rows, 0 lint errors, 2 length warnings).

**What I could and could not check.** I ran the Svelte front end in a browser through Vite. That is the app
with no Tauri backend behind it, so the data screens show their error states. I did not run the packaged
Tauri app against a real `gh` account, so what a client sees with real data is not reviewed. Everything below
marked "seen" was on screen; the rest comes from reading the spec, code and docs.

## Person's decisions

1. **Approve or reject U36** (draft revision of U7: add the "Where are your clones?" first-run step). Item #229 cites U7 and builds that step.
2. **Snooze presets.** The ask names 1h / 4h / tomorrow / custom; the app offers 1 hour / 1 day / 1 week. Decide which is right, then a row must say so.
3. **Question rows marked approved.** D7 (retention days), N8 (auto-update in v1?) and I7 ("Assumed; to confirm") are open questions or unconfirmed assumptions carrying `approved`. N11 answers D7 (30 days). N17 answers N8 but is now in v0.5. Confirm and retire, or answer.
4. **Rows beyond the ask.** U21 (focused review queue), U22 (stacked PR context), D9 (private notes and checklists), I14 (waiting-PR reminders) are approved and built, and none is in the ask. Confirm these are wanted.
5. **Rigor rows in the client spec.** `RI103651` and the `RG…` rows are pullboard internal housekeeping marked `approved`, with no remedy proven. Keep them out of the client's spec, or mark them so they do not read as requirements.

## Findings, ranked by what the client sees first

### 1. The Inbox opens with a stray "Repos and orgs" panel and an error nobody caused (seen)
- **What:** The Mute panel is mounted above every inbox view. It shows empty "Orgs" and "Repos" boxes and the message "Couldn't save the repo mute. Try again." on load, before the user has done anything.
- **Where:** `src/App.svelte` (the `Mute` mount in the inbox branch); `src/lib/workspaces/Mute.svelte`.
- **Why it matters:** It is the first thing seen on the home screen. It is not in the ask or the canvas, which put repo muting in Workspaces (U32). An alert with nothing at stake.
- **Fix:** Move muting into the Workspaces view (item #227) and remove the panel from the inbox. Show a mute error only after a mute attempt fails.

### 2. Error text shows a raw code (seen)
- **What:** "Couldn't load the inbox … Code: Unknown".
- **Where:** `src/lib/inbox/Inbox.svelte:231`.
- **Why:** Jargon on the main screen. "Unknown" tells the user nothing and cannot be acted on.
- **Fix:** Show plain words per cause (offline, rate limited, `gh` not signed in) as DESIGN.md and U19 describe; keep the code in the log only.

### 3. Many screens the ask lists are built but not reachable (code)
- **What:** The command palette, keymap help, Workspaces, worktree manager, open-in-worktree confirmation and progress, cleanup suggestion and stacked-PR context are components with tests that `App.svelte` never mounts. Their rows are `approved` or already landed.
- **Why:** The client asked for these screens (ask items 3, 4, 6). Rows can read as met while a user cannot reach the feature.
- **Fix:** v0.4 items #213, #217, #215, #218, #219, #227, #228. Count a UI row as met only when a clause proves it on the real path.

### 4. Rows met to the letter, missing what was meant
- **Snooze:** U8/U25 and I10 say snooze works with an undo toast; none states the presets. Result: 1 hour / 1 day / 1 week against the ask's 1h / 4h / tomorrow / custom. See decision 2.
- **Row detail:** the ask wants "N new since last viewed" on each row and a one-line explanation beside the reason chip. No row asks for either. U11 covers only the detail card.
- **Palette:** U16/U30 filter PRs only; the ask also wants filtering by repo, org, label and author in the palette.
- **First run:** U7 omits the clone-folder step the ask lists (U36 fixes it).
- **Narrow windows:** the ask wants graceful layout down to about 900px. No row says so; the app's default window is 1100×720.
- **Fix:** add one row per item above, or record in SPEC why it was cut as `wont`.

### 5. Rankings disagree (spec)
Same behaviour, different tier or two rows:
- Tray: N1 must, N9 aim.
- Palette: U16 aim, U30 must.
- Worktree manager: U13 must, U28 aim.
- Retention: N4 aim, N11 must. Query speed: N7 aim, N12 aim. Clean install: N6, N13.
- Notifications: N2, N10, N14, N18–N22 overlap.
- Workspaces: U15, U31, U32. Keys: U5, U23, U24. Search: U14, U26, U27. Undo: U8, U25.
- **Why:** The client cannot tell what is required. Verification can pass on the weaker row.
- **Fix:** keep one row per behaviour; mark the superseded one `retired`, never delete it.

### 6. No README, and docs describe things that do not exist
- **What:** There is no project README. `docs/implementation-plan.md` describes `src/lib/{components,views,tokens.css}`, a `justfile`, eslint and prettier, `tauri-plugin-window-state` and `tauri-plugin-global-shortcut`. None exists. The real layout is `src/lib/<area>/` with tokens in `design/tokens.css`.
- **Why:** A new reader cannot tell what the product is or how to run it.
- **Fix:** write a short README (what it is, how to run it, `pnpm tauri dev`, `gh` requirement, read-only promise). Mark the implementation plan as the original plan, not the current layout.

### 7. Demo and test data
- Test fixtures use the handle `tomh` (`src/lib/stores/query.test.ts`, canvas Onboarding). This looks like the person's real handle. Replace with an invented name such as `jordan-dev` in tests and the canvas.
- Canvas data uses invented orgs ("northwind", "lumen-labs", "render-core"); that is fine.

### 8. Packaging scope moved
- N15 (macOS DMG), N16 (Windows MSI) and N17 (auto-update) were the old v0.4 scope and are now v0.5, with no items. K6 says macOS and Windows "follow later", which holds. N8 still reads as undecided.

## Not found
- No row was deleted or renumbered (`pullboard spec check`: 0 errors).
- Nothing in the product addresses the evaluator instead of the work.
- Row-length warnings only: D8, RI103651, and four `RG…` rows in DOCTRINE.md.
