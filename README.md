# Octoloco

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/inbox-dark.png">
    <img alt="Octoloco: a PR inbox with the review queue on the left and the selected pull request on the right" src="docs/screenshots/inbox-light.png" width="900">
  </picture>
</p>

Octoloco is a GitHub pull request inbox for people who review a lot of code.
It pulls your open PRs into a local cache and sorts them into one list that
tells you what needs *you* right now, and why. Work the list down to zero, and
a PR only comes back when something new happens on it.

Built with Tauri 2, Svelte 5 and Rust. It only
reads GitHub, except when you yourself submit a review, comment, answer or
resolve a review thread, or ask a reviewer again.

**[Documentation](https://github.com/tomheller/octoloco/wiki)**: getting started, features and workflows, with screenshots.

## What it does

- **One inbox, one reason per PR.** Every open PR you are involved in lands in
  *Needs me* or *Waiting*, with a single reason in plain words: review
  requested, re-review requested, new commits since your review, changes
  requested, CI failing, merge conflict, ready to merge, behind base, draft,
  awaiting reviewers, and more. Team review requests count as yours.
- **Inbox zero that stays zero.** Mark a PR done, snooze it, or pin it. A done
  PR resurfaces only when someone else acts on it after you; your own activity
  never brings it back. Everything is undoable.
- **Local-first.** It opens instantly from a SQLite cache and works offline.
  Sync batches GraphQL queries per org, watches the rate limit and backs off,
  and notices closed and merged PRs.
- **Search that understands PRs.** Type free text, or filter with `repo:`,
  `org:`, `label:`, `author:`, `reason:`, `age:` and `is:stale`, with
  suggestions drawn from your own PRs. Save a filter to reuse it.
- **A detail pane built for triage.** Overview, activity, the conversation,
  review threads, checks and changed files, with what is new to you marked, plus a private note and checklist per PR that
  never leave your machine.
- **A review view.** Read the changes over the whole window, from your local
  clone: unified or side by side, files marked viewed until they change, and
  only what is new since your last review, even after a force push. Comment on
  lines, files or a marked area of an image, suggest a change the author can
  apply on GitHub, then approve, comment or request
  changes in one go. Images compare side by side, as an onion overlay, with a
  swipe or pixel by pixel.
- **Your assistant can go first.** Octoloco has no AI of its own. Connect an
  assistant you already use over MCP, and it reads a PR and stages comments;
  you check each one, and only you send them.
- **From inbox to editor in one key.** Open a PR in its own git worktree, next
  to your clone, and launch your editor or terminal there. Your main working
  tree is never touched, and a worktree is only removed after a clean-status
  check and your confirmation.
- **Several GitHub accounts.** Add a work or enterprise account alongside your
  own; each PR is judged as the account that owns it.
- **Quiet notifications.** Desktop alerts for the reasons you choose, with
  quiet hours and an optional sound.
- **Keyboard first.** `/` searches, `Ctrl/Cmd K` opens the command palette,
  `j` and `k` move through the list. Light and dark themes follow your system.

<p align="center">
  <img alt="Search suggestions while typing author:" src="docs/screenshots/search-dark.png" width="440">
  <img alt="The Checks tab of a pull request" src="docs/screenshots/detail-checks-dark.png" width="440">
</p>

## Install

Download the file for your system from the
[latest release](https://github.com/tomheller/octoloco/releases/latest):

| System | File |
|---|---|
| Windows | `x64-setup.exe` |
| macOS, Apple silicon | `aarch64.dmg` |
| macOS, Intel | `x64.dmg` |
| Linux | `.AppImage`, or `.deb` for Debian and Ubuntu |

You also need `git` and the [`gh` CLI](https://cli.github.com/), signed in with
`gh auth login`.

The apps are not signed with an Apple or Microsoft certificate, so the first
start shows a warning. On Windows choose *More info*, then *Run anyway*. On
macOS try to open it once, then choose *Open Anyway* under System Settings >
Privacy & Security. On Linux, make the AppImage executable first.

Octoloco looks for new versions and offers to install them; you can switch the
check off in Settings.

## To build it yourself

- The [`gh` CLI](https://cli.github.com/), signed in with `gh auth login`.
  Octoloco gets all its GitHub data through `gh`.
- Node.js and pnpm.
- A Rust toolchain and the [Tauri 2 prerequisites](https://tauri.app/start/prerequisites/)
  for your platform.

## What it writes

Only what you click to send: a review from Finish review, an answer to a review
thread, resolving or reopening one, a general comment, and asking a reviewer of
your own PR to look again. Until then your comments stay on your machine.
Everything else is allow-listed read operations,
and anything that would write is rejected. It never asks for a token and never
writes one to disk or to its logs; all authentication goes through `gh`.

## Run it

```sh
pnpm install
pnpm tauri dev
```

To try the real app on realistic data without GitHub, run `pnpm dev:seed`.
It seeds a local database in `.dev-data/` (about a dozen PRs covering every
inbox reason, a pinned one, a finished one, a lockfile-heavy one and a bot
author), starts `pnpm tauri dev` against it with background sync off, and
never touches your own database. What you mark done stays for the next run;
`pnpm dev:seed -- --reset` starts over with fresh data. It works through two
environment variables you can set yourself: `OCTOLOCO_DATA_DIR` (where the
database lives) and `OCTOLOCO_NO_SYNC=1` (no background sync).

On Linux, `pnpm install:local` builds the release app, links it to
`~/.local/bin/octoloco` and adds a launcher entry. Run it again to update the
installed app. It shares its data with `pnpm tauri dev`, so do not run both at
once.

Other scripts: `pnpm test` (vitest), `pnpm check` (svelte-check),
`pnpm build` (frontend build).


## Connect an assistant

Switch it on in Settings > AI assistants, and add the JSON shown there to your
assistant's MCP servers. It starts `octoloco mcp`, which talks over stdin and
stdout only. Ask for a first read of a PR in your inbox whose repo is cloned on
this machine; the staged comments show up in the review view, marked as not
checked. What the assistant reads goes to whoever runs it.

## Where things live

- `src/lib/<area>/`: the Svelte UI, one folder per area (`inbox`, `orgs`,
  `palette`, `review`, `shell`, `status`, `stores`, `workspaces`, `worktree`, and so on).
- `src-tauri/src/`: the Rust side (`gh`, `git`, `db`, `sync`, `inbox`,
  `commands`, and `mcp`, the server for assistants).
- `design/tokens.css`: design tokens (colors, type, spacing).
- `SPEC.md`: the requirements. `DESIGN.md`: the design. `DOCTRINE.md`: house rules.
- `docs/`: design notes, including the [release plan](docs/release-plan.md).

## Status

Octoloco is in active development. It is developed on Linux; the packaged macOS
and Windows apps have had little testing so far.

## License

MIT, see [LICENSE](LICENSE).
