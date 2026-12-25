# Octoloco — Design

Local-first desktop app (Tauri + Svelte) that gets one developer to inbox zero on GitHub pull requests.
Calm, fast, keyboard-driven. **Read-only against GitHub, except on your click**: a review you submit
(Finish review), an answer to a review thread, and resolving or reopening one. Everything else is *open in browser* or a local git action (worktree, open in
editor/terminal). All triage state (done, snooze, pin, last-seen)
lives in the local SQLite cache — see `docs/schema.sql` and `docs/sync-design.md`.

- Live canvas (hi-fi screens, current look): https://claude.ai/artifact/5dmunZhL1WFFeYqvPAoD3A
- Screen definitions: `design/canvas/*.dc.html` (+ `design/canvas/canvas.json` for layout)
- Tokens: `design/tokens.css` — import once, theme with `data-theme` on `<html>`
- Logo, app icon, tray icons, badges: `design/logo/` (overview: `design/logo/preview.png`)

The `.dc.html` files are reference markup, not production code. Each is a self-contained HTML page
(inline styles + a small `renderVals()` data block); read them for exact structure, spacing and copy.

---

## 1. Core model

Every open PR is in exactly one bucket:

| Bucket | Meaning | Default UI |
|---|---|---|
| **Needs me** | Ball is in my court | Expanded, sorted by priority |
| **Waiting** | Ball is with others | Collapsed summary row |
| **Done** | I cleared it | Collapsed "Done recently"; resurfaces automatically |

**Pinned** is orthogonal (a pin keeps a PR visible in any bucket). **Snoozed** hides a Needs-me item until a time.

### Primary reason (exactly one chip per Needs-me row)

Priority order, highest first. Tone → token pair `--{tone}-bg / --{tone}-fg`.

| Reason | Icon | Tone | Applies when |
|---|---|---|---|
| Review requested (incl. via my team) | eye | needs | I or my team is a requested reviewer, I haven't reviewed |
| Re-review requested | rereview | needs | Re-requested after my review |
| New commits since my review | commit | needs | Pushes after my last review |
| New replies in my threads | reply | needs | Replies in threads I started/participated |
| Mentioned | at | needs | @me / @my-team since last seen |
| Changes requested | changes | attn | My PR, a reviewer requested changes |
| CI failing | xc | fail | My PR, required checks failing |
| Merge conflict | conflict | fail | My PR, not mergeable |
| Unresolved threads | thread | attn | My PR, open threads awaiting me |
| Ready to merge | cc | ok | My PR, approved + green + mergeable |
| Behind base | behind | neutral | My PR, behind base branch |

Waiting reasons (sand `wait` tone, small): Awaiting reviewers (eye), Awaiting author (user), CI pending (pend), Draft (draft).

### Lifecycle

```
Waiting ──ball moves to me──▶ Needs me ──e──▶ Done ──relevant new activity──▶ Needs me · back
Needs me ──s──▶ Snoozed ──time reached OR human activity aimed at me──▶ Needs me · back
```

---

## 2. Screens (canvas artboards)

| # | Screen | File(s) |
|---|---|---|
| 1 | Inbox (light / dark+toast / inbox zero) | `Main`, `InboxDark`, `InboxZero` |
| 2 | PR detail split view (light / dark) + tabs | `Detail`, `DetailDark`, `DetailTabs` |
| 3 | Worktree flow + Worktrees manager | `Worktree`, `WorktreeManager` |
| 4 | Command palette | `Palette` |
| 5 | Search + saved filters | `Search` |
| 6 | Workspaces & repos | `Workspaces` |
| 7 | Settings | `Settings` |
| 8 | First-run onboarding | `Onboarding` |
| 9 | Status / error states | `States` |
| 10 | Tray / menu-bar popover | `Tray` |
| – | Component sheet (light + dark) | `Components` |
| – | Token sheet | `Tokens` |
| – | Interaction notes | `Interactions` |

Every artboard takes a `dark` prop (a Tweak); `MainDark` imports `Main` with it on. `Main` is a working prototype: rows select, tabs switch.
`Components`, `Tokens` and `Interactions` are refreshed to the same look; `design/tokens.css` is the source of truth.

### Inbox anatomy
Title bar (search `/`, Commands `⌘K`, sync status, account) · labelled sidebar 216px
(Inbox count, Pinned, Snoozed, Waiting, Done, Orgs, Workspaces, Saved filters, Worktrees, Settings, gh status) ·
header with big **"N left"** + today's progress · reason filter chips · sections Needs me / Pinned / Waiting (collapsed) /
Done recently (collapsed) · keyboard hint footer.

**Row** (60px, grid `1fr | auto`): avatar · title, with the **reason chip (text + glyph) under it** next to `repo#num · author` ·
right meta `new-activity (human/bot) | CI glyph | review decision | +add −del | age`. The longer reason explanation is the chip tooltip.
Selected row: `--surface` card with a 1.5px inset `--needs` ring and `--shadow-pop`; meta swaps for action buttons
(Done e, Snooze s, Pin p, Open o, Worktree w). Resurfaced rows carry a dashed `back · new activity` tag.

### PR detail
Split view: 216px sidebar + 400px compact list + detail. Header (breadcrumb, branch → base, title,
reason chip, checks, my review state, diff size, actions). **"Changed since you last looked"** card
(new commits, replies, re-request, bot updates; *Mark seen*). Tabs: Overview · Activity · Conversation · Review threads ·
Checks · Files changed (list only). Sections are flat (a quiet label over the body, no nested cards) and tab counts are plain numerals. Timeline has a "New since you last looked" divider; bot events are compact
single lines (collapsible). Right panel 272px: reviewers (user/team/bot + state), Local (clone, worktree), labels, branch.

### Review view
Fills the window over the app (`r`, or Review changes). Header: PR, viewed progress, Finish review with the number of
comments not sent yet.
Tools: All changes / Since my review, Unified / Side by side, Hide whitespace. File tree on the left with a
viewed box per file, one file at a time on the right, keys in the footer. Added lines use `--ok-bg`, removed
ones `--fail-bg`, the changed part of a line a stronger tint of the same. Files by folder or in *Reading order* (`o`). A moved block is grey instead of green or red, with *Moved from* and the way
there. Images: Side by side · Onion ·
Swipe · Pixel diff, at Fit, 100% or 400%.

**Comments** all look the same (a card with its place, a chip and the text): *Not sent yet* on mine that wait, author
and time on those from GitHub, resolved ones folded. A line comment sits under its last line, a file comment under the
file's name, an image comment under the image with the number of its area. Drag over the line numbers, or shift-click,
for several lines; a `+` shows on the numbers that take a comment. *Mark an area* on an image draws a numbered box.
*Suggest a change* (Ctrl G) puts the lines in the comment to edit; a suggestion reads as a small diff, old lines over new.
A thread from GitHub has *Reply* and *Resolve*; the answer waits under it (*Add to review*) or goes out (*Send now*).
*Keep private* makes a comment a note that is never sent. *Saved replies* (Ctrl .) puts in a text used before.
Typed text is never thrown away: leaving a comment open keeps it as a waiting one.

A comment an assistant staged (U82) says *From <name>, not checked* in the attention colours and has *Add to review* first.
*To check: n* in the tools goes through them (`i`); Finish review says how many are left out, and the detail pane's
*Review changes* button how many wait. Editing one or keeping it private also counts as checked.

**Before the changes**: *Description and conversation* sits above the files (`a`): what the PR is for, then review summaries
and general comments with who, verdict and time. It comes first on a PR nothing was read of yet. Markdown keeps the app's
own type and sizes; pictures are links; a bot's long report is folded.

**Beside the changes**: what failing checks say sits at its line with the red cross of a failed check (`e` for the next one).
*Find in repo* (`g`, or Ctrl/Cmd and a click on a name) opens on the right, over nothing. On my own PR the left pane switches
between *Files* and *Feedback* (`t`), a checklist. A stack shows as one row of its PRs under the header (`[` and `]`).

**Finish review** (`r`) is a popover under its button and the only place that sends: Comment / Approve / Request
changes / Only mark as reviewed (stays local), a summary, the waiting comments, and above the button in words what is
missing or what went wrong. On my own PR, Approve and Request changes are off. The button says what it will do.

---

## 3. Visual rules

- **Never color-only.** Every status has a distinct glyph shape; color reinforces.
  CI: ✓ circle (pass) · ⊗ circle (fail) · half-filled circle (running) · dash (none).
  PR state: open / dashed circle draft / merged / closed.
- **Human vs bot.** Human = round initials avatar. Team = outlined square with users icon.
  Bot = filled `--bot-bg` square with bot icon + `BOT` tag, `--bot-fg` name. Bot color is never used for humans.
- **One loud thing per row** — the reason chip. Everything else is muted meta.
- **One primary button per view** (`--primary`). A button that repeats in every row (Clone) is never primary.
- **Inbox zero** is quiet: concentric hairline rings + check, "Inbox zero", next-up links (snoozed returning, waiting). No confetti.
- Light and dark are equal citizens; dark uses lighter tints for fg and deep low-chroma bgs. Text ≥ 4.5:1 everywhere.
- Fonts: Geist (UI), Geist Mono (repo#num, SHAs, paths, sizes, kbd) with tabular numerals, Instrument Serif for the "N left" count and page titles.
- Surfaces are warm paper (`--bg #F6F5F1`), the accent is ultramarine (`--primary #3D3DE8`; dark `#A3A3FF`). Settings-style pages are flat: hairline-separated rows, no card boxes.
- **List pages** (Repos, Worktrees) share one frame: title and count with the page's buttons on the right; below it filter, Show and Sort by from the left; then rows in one bordered card. Snoozed, Waiting, Done and Pinned carry the same title.
- **Branch map** (from a repo's row) takes the Repos page's place. The default branch runs down the left as a quiet line; branches are the accent colour and join it below their lowest PR, with the newest of a stack on top. A filled dot needs me. Changes in between are one small row ("6 changes earlier"). Everything the lines say is also said in words.
- Removed lines are written with a minus sign (−38), never a hyphen.
- Icons: 24-grid stroke icons, 1.8px stroke, round caps (Lucide-compatible shapes). Sizes 13–17px.

## 3b. Logo, tray & badges (`design/logo/`)

**Mark** — eight rounded segments (*octo*) form an open ring around a check (*inbox zero*). White on an
indigo tile (`#5B54EE → #4239CF`, vertical), or single-colour. Wordmark: lowercase **octoloco**, Inter SemiBold,
−2% tracking, outlined (no font dependency). Keep clear space ≥ ¼ tile around the lockup; never recolour the
segments individually, rotate the mark, or put the check outside the ring.

| File | Use |
|---|---|
| `app-icon.svg`, `png/app-icon-1024.png` | App icon (macOS grid, 824 tile in 1024). Source for `pnpm tauri icon design/logo/png/app-icon-1024.png` |
| `app-icon-fullbleed.svg` | Full-bleed variant (store listings, social) |
| `mark.svg` | `currentColor` mark for the UI (replaces the circle-check placeholder in the title bar) |
| `mark-indigo/ink/white.svg` | Single-colour marks |
| `logo-light.svg`, `logo-dark.svg` (+ `@2x` PNG) | Lockups for README / about screen |
| `generate.py` | Regenerates everything (`pip install fonttools`, needs `rsvg-convert` + Inter) |

**Tray icon** — same ring; the centre carries state:

| State | Glyph | When |
|---|---|---|
| zero | ring + check | Nothing needs me |
| needs | ring + filled dot | ≥ 1 Needs-me item (count goes in the badge / title) |
| sync | ring, 3 bright + 5 dim segments, 8 frames rotating ~90 ms | Sync running (stop after sync; ≤ 1 loop if < 700 ms) |
| offline | dimmed ring + dash | No network; cached data |
| error | ring + "!" | gh not authenticated / sync failing |

Platform handling:

- **macOS** — `tray/macos/*Template(@2x).png`: black + alpha only, set as template so the menu bar tints it.
  Colour is not allowed here, so the count is shown as the tray **title** text next to the icon (`9`), not a badge.
  Dock badge uses the system badge (`set_badge_label`), no custom art.
- **Windows / Linux** — `tray/dark-panel/` (light glyph, default for Win 11 and most Linux panels) and
  `tray/light-panel/` (dark glyph). Pick by OS theme and swap on theme change.
  - Count badge `tray-needs-{1..9,9plus}`: indigo `#4F46E5` circle/pill, white Inter Bold digits, cut out of the ring
    with a 2px gap so it reads on any panel. Use at 22px+ only.
  - At 16px use `tray-needs-dot` (no digits — they're illegible) and put the count in the tooltip.
  - `tray-error-badge`: red `#C2362B` "!" badge; overrides the count.
- **Windows taskbar overlay** — `overlay/overlay-{1..9,9plus,error}`: 16px circle with white ring, set via
  the taskbar overlay icon API when the window is open.

Badge rules: count = Needs-me items only (not Waiting, not snoozed, not muted repos). Above 9 show `9+`.
Error beats count; offline shows no badge. Inbox zero shows the check, never a `0`.

## 4. Tokens (summary — full list in `design/tokens.css`)

| Semantic | Light bg / fg | Dark bg / fg |
|---|---|---|
| needs-me | `#E9E9FF` / `#2E2EB8` | `#26264D` / `#CFCFFF` |
| attn (changes) | `#FFE9D6` / `#8F3A05` | `#3A2412` / `#FFBE94` |
| failure | `#FDE4E1` / `#9B1C14` | `#3C1714` / `#FFA89F` |
| success | `#DDF3E4` / `#17613B` | `#12301F` / `#86DBA9` |
| pending / waiting | `#F1ECDD` / `#66531F` | `#2B261A` / `#DFCFA4` |
| done / neutral | `#ECEAE4` / `#45434D` | `#24232A` / `#C9C7D1` |
| bot | `#EFE9F8` / `#5B3D96` | `#2A2238` / `#CBB3F7` |

Type: count 64/400 serif · title 24/600 · heading 15/650 · row 13.5/500 · body 13/400 · chip 12/600 · label 11/600 caps · mono 11.5.
Spacing 4px base (2, 4, 6, 8, 12, 16, 20, 24, 28, 40). Radii 4 / 7 / 10 / 12 / 14 / 18 / pill.
Sizes: row 60 (compact 44), title bar 44, sidebar 216, split list 400, detail min 560.

## 5. Components (Svelte, no UI framework)

Plain Svelte components styled with the CSS variables above. Suggested set:

| Component | Props (sketch) |
|---|---|
| `ReasonChip` | `reason: Reason` → derives `icon`, `tone`, `label` from one map |
| `StatusGlyph` | `kind: 'ci' \| 'review' \| 'pr'`, `state` |
| `PrRow` | `pr`, `selected`, `compact`, `on:done/snooze/pin/open/worktree` |
| `Avatar` | `actor: {kind:'user'\|'team'\|'bot', login, initials}` |
| `ReviewerChip` | `actor`, `state` |
| `TimelineItem` | `event`, `isNew`; bots render compact |
| `FilterChip` | `label`, `value?`, `active`, `removable` |
| `Toast` | `message`, `undo?: () => void`, `icon` |
| `Popover` | anchor element, `placement`; used by Snooze, Worktree, Locate clone |
| `Kbd` | `keys` |

Keep a single `REASONS` map (label, icon, tone, priority) shared by chip, filter chips, sort and tray.

## 6. Interaction notes

**Done (e)** — row collapses (120ms height+fade); focus moves to the *next* row; count ticks down. Toast
"Done · repo#n — comes back on new activity" with Undo (⌘Z), 6s, paused on hover. Store `done_at` +
`last_seen_event_id`. `x` multi-selects; `e` applies to all with one toast.

**Snooze (s)** — popover anchored to row: 1h, 4h, Tomorrow 09:00, Next week, Custom (keys 1–5; ↵ = last used).
Returns at time to top of Needs me with "back · snooze ended". Wakes early only on *human* activity aimed at me.
Bots never wake a snooze.

**Resurface** — each sync replays events after `done_at` against relevance rules (new commits on a PR I reviewed,
replies in my threads, re-review, mention, review/CI flip/new conflict on my PR). Bot activity counts (CI status by
default; configurable), muted bots never count. Item returns with dashed "back · new activity"; opening it lands on
"Changed since you last looked". Irrelevant activity updates Done silently.

**Controls** — no browser-native control shows: menus are `ui/Select` (a button plus listbox, keyboard and screen-reader complete), checkboxes and radios are restyled globally in `app.css`, `class="switch"` makes a checkbox a switch, buttons use `.btn` (`.primary` for the one main action, `.sm` for compact). Times and dates are `ui/TimeField` and `ui/DateTimeField` (built on Select); number fields keep the platform editor without spin arrows. `/` and the title-bar search work on every screen: they filter the inbox, focus the Repos filter, or jump to the inbox first.

**Details pane** — header (repo#number, branch chips, title, status chips, URL), an action bar (Open in browser, Mark done as the one primary, Snooze, Pin), the changed-since banner, tabs with an underline, then cards (`DetailSection`): Overview (flat facts, a quiet caption over each value, then the description at 13.5px/1.6, max 68ch), Stack, and Private notes & checklist side by side; Conversation ends in a *Comment* button that opens the same box as a thread answer. What is new to me carries a "New" chip in the needs colours, and its tab says "2 new" until it is opened. Reviewers (state chips; on my own PR *Ask again*, then "Asked again") and Local sit in a sticky right column from 860px.

**Sync cadence** — Settings picks the sync interval (30 s to 1 h) and the closed-PR check interval (5 min to 6 h); stored as `sync_interval_s` (floor 10 s) and `sweep_interval_s` (floor 60 s).

**Settings layout** — a sticky section nav (highlights the section in view; becomes a wrapped row under 1000px) beside five cards: Appearance, Notifications, Sync & commands, GitHub accounts, GitHub status. Every card is a header (title + one-line note) over setting rows: name and help text on the left, the control on the right (long values such as paths and commands take a full-width row). Booleans are switches, the theme is a segmented control, notification reasons are toggle chips, and rate limits carry a small remaining-quota meter. Cards that save together (Sync & commands) end in a footer bar with the one primary Save.

**Accounts** — Settings has a *GitHub accounts* card. gh's active account is listed as always on; every other signed-in account has a *Sync <login>* switch, off by default. With two or more accounts an *Org owners* list lets an org be handed to another account (it turns off until re-enabled). With two or more accounts each inbox row carries a small account pill after the repo reference, `account:` joins the search keys, and the wizard's org step shows the extra accounts' switches with each org's owner.

**Orgs in the sidebar** — each enabled org is a button: letter tile, name, and how many of its PRs need you. A click sets the inbox's `org:` filter to that org (pill above the list, entry highlighted) and shows the inbox; a second click takes it off.

**Empty pages** — `ui/EmptyState`: icon badge, a short title, one or two sentences on what the page is for and how to fill it, and a button when one step does it. PR lists keep the quiet rings of inbox zero with their own icon and words.

**Worktree (w)** — pre-check clone mapping (unmapped → disabled with reason + *Clone it here* / *Locate clone…* / copy
`gh repo clone …`). Confirm popover pre-fills `<repo>.worktrees/pr-<n>` next to the clone (clones live at `<root>/<org>/<repo>`, root default `~/code`), editable,
"fetch origin first", "then open in" remembered. Progress streams real git steps; Esc cancels and removes a
half-created folder. Result: ↵ editor, ⇧T terminal, reveal. Existing path → reuse + fast-forward or choose another.
Cleanup is only *suggested* (merged/closed), always confirmed, warns on uncommitted/unpushed work, keeps branches
unless explicitly ticked.

**Keyboard** — j/k move · ↵ open · e done · s snooze · p pin · o browser · w worktree · x select · / search ·
⌘K palette · g i inbox · g w waiting · g 1–9 workspace · [ ] detail tabs · ⌘Z undo · esc close · ? cheat sheet.
Single-letter keys are scoped to the focused region and ignored inside inputs.

**List** — virtualized, fixed row heights, overscan 8. Reads from SQLite only; sync diffs in place.
Selection keyed by PR id, survives syncs; new items above viewport show a "N new above ↑" pill instead of shifting.

**Responsive** — wide windows: the detail content stops at 1280px (centred) and the reviewers column grows to 340px once it has 1200px; long names wrap or truncate with a tooltip, never reflow the header. ≥1280: full sidebar; detail open → icon rail. 1100–1280: list 360px, reviewers panel becomes a
chip row under the header. <1100 (min ~900): detail replaces list (esc back), filter row scrolls horizontally, row
meta drops review then size (keeps chip, CI, age). Reduced motion → opacity-only transitions.

**Status states** — title-bar pill: Synced · Syncing n/N · Offline (cached hh:mm) · Rate-limited (resets hh:mm) ·
gh not authenticated. Banners only when something is blocked; the cache always stays usable. Per-org sync failures
(e.g. SAML SSO 403) are scoped to that org with "Authorize SSO in browser".
