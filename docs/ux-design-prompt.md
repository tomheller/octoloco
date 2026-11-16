# UX design prompt: Octoloco

Design the screens for **Octoloco**, a local-first desktop app (Tauri + Svelte) that helps one developer reach **inbox zero on GitHub pull requests**. Inspired by GitKraken Launchpad, but faster, calmer and keyboard-driven. It is read-only against GitHub: it never approves, comments or merges. All actions are "open in browser", or local git actions (checkout, open in a worktree, open in editor/terminal).

## User and context
- One developer who is both a PR author and a reviewer, across 2-3 GitHub orgs and 50+ repos.
- Main goal: **inbox zero**. At any moment, answer "what needs me right now?" and let me clear it.
- Data comes from a local SQLite cache, so the UI is instant; background sync shows a subtle "last synced" state.

## Core concept
Every open PR has one of three states:
- **Needs me**: I must act (the UI always shows the single primary *reason*).
- **Waiting**: ball is in someone else's court (collapsed by default).
- **Done**: I marked it handled; it **resurfaces automatically** when new relevant activity arrives (including bot activity), shown with a "Back: new activity" marker.

Reasons (show as a small chip + one-line explanation):
- As reviewer: Review requested (also via my team), Re-review requested, New commits since my review, New replies in my threads, Mentioned.
- As author: Changes requested, CI failing, Merge conflict, Unresolved threads, Ready to merge, Behind base.
- Waiting: Awaiting reviewers, Awaiting author, CI pending, Draft.

## Screens to design
1. **Inbox (home)**: the main screen.
   - Top: big count of "Needs me" and progress feel (e.g. "4 left"), plus a calm empty state for inbox zero.
   - Sections: Needs me (grouped or filterable by reason), Pinned, Waiting (collapsed), recently Done (collapsed).
   - Row: repo + number, title, author avatar, reason chip, CI status dot, review decision, +/- size, age, bot/human activity indicator, "N new since last viewed".
   - Row actions on hover/keyboard: Done, Snooze (1h / 4h / tomorrow / custom), Pin, Open in browser, Open in worktree.
   - Left rail: orgs, workspaces (custom repo groups), saved filters, and settings.
2. **PR detail pane** (split view next to the list, not a new page).
   - Header: title, repo, branches, author, labels, state, quick actions.
   - "Changed since you last looked" summary at the top (N new commits, new reviews/comments, CI changes).
   - Tabs or sections: Overview, Activity timeline, Review threads (resolved/unresolved), Checks, Files changed (list with +/-; no diff editor needed in v1).
   - Reviewers panel showing individuals and teams with each one's state.
3. **Worktree flow**: "Open in worktree" action, a confirmation popover showing the target path (central `~/worktrees` by default), progress, and result with "Open in editor / terminal". Plus a **Worktrees manager** list: repo, PR, branch, path, PR state, "clean up" suggestions for merged/closed PRs (always confirm).
4. **Command palette (Cmd/Ctrl+K)**: jump to PR, filter by repo/org/label/author, run actions.
5. **Search & saved filters**: query bar with chips (repo, org, label, author, reason, age, stale) and a "Save filter" action.
6. **Workspaces & repo management**: toggle orgs, include/ignore (mute) repos, create custom workspaces, map repos to local clones (scan folders).
7. **Settings**: sync interval, stale threshold (days), worktree root and layout, editor and terminal commands, muted bots, `gh` auth status, rate-limit meter.
8. **Onboarding/first run**: check `gh` is installed and authenticated, pick orgs, pick clone folders, first sync progress.
9. **Status and error states**: syncing, offline, rate-limited (show remaining and reset time), `gh` not authenticated, repo not cloned locally (disable worktree with a "locate clone" action).
10. **Tray/menu-bar popover** (compact): count of Needs me and the top 5 items.

## Interaction and keyboard
- Keyboard-first: `j/k` move, `Enter` open detail, `e` mark done, `s` snooze, `p` pin, `o` open in browser, `w` open in worktree, `/` search, `Cmd/Ctrl+K` palette, `g i` go to inbox.
- Undo toast after Done/Snooze.
- Dense but readable list; comfortable at 100+ rows (virtualized).

## Visual direction
- Calm, focused, developer-tool aesthetic; not noisy. Light and dark themes with equal care.
- Dense information hierarchy: the reason chip is the loudest element in each row; CI and review state are small, color-coded but never color-only (icons/shapes too, for accessibility).
- Clear distinction between human and bot activity.
- A satisfying but subtle inbox-zero empty state.
- Desktop window sizes 1280-1920px wide; also make the layout degrade gracefully to ~900px.

## Deliverables
- High-fidelity screens for items 1-10 (light and dark for Inbox and PR detail).
- A small component set: PR row, reason chip, status dots, activity timeline item, reviewer chip (user/team/bot), toast, popover, filter chip.
- Design tokens: colors (semantic for needs-me / waiting / done / success / failure / pending), type scale, spacing, radii.
- Brief interaction notes for Done/Snooze/resurface and the worktree flow.

## Constraints
- Svelte-friendly: simple component structure, no reliance on heavy UI frameworks.
- Read-only: do not design approve, comment, merge or review-submission UI.
