# Octoloco

Octoloco is a read-only GitHub PR inbox-zero desktop app for one developer. It
caches your pull requests locally and helps you work the list down to zero.
Built with Tauri 2, Svelte 5 and Rust.

## Requirements

- The [`gh` CLI](https://cli.github.com/), signed in with `gh auth login`.
  Octoloco gets all its GitHub data through `gh`.
- Node.js and pnpm.
- A Rust toolchain and the [Tauri 2 prerequisites](https://tauri.app/start/prerequisites/)
  for your platform.

## Read-only

Octoloco only reads GitHub. It never changes GitHub state: no comments,
reviews, merges or other writes.

## Run it

```sh
pnpm install
pnpm tauri dev
```

Other scripts: `pnpm test` (vitest), `pnpm check` (svelte-check),
`pnpm build` (frontend build).

## Where things live

- `src/lib/<area>/`: the Svelte UI, one folder per area (`inbox`, `orgs`,
  `palette`, `shell`, `status`, `stores`, `workspaces`, `worktree`, and so on).
- `src-tauri/src/`: the Rust side (`gh`, `git`, `db`, `sync`, `inbox`,
  `commands`).
- `design/tokens.css`: design tokens (colors, type, spacing).
- `SPEC.md`: the requirements.
