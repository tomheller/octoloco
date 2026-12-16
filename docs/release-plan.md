# Release and auto-update plan

Status: steps 1 to 7 of the build order are done (version and release scripts, signing
keys, updater config, release workflow, the in-app updater and its Settings card, database
backup and downgrade protection). Step 8's tooling and checklist
([release-checklist.md](release-checklist.md)) were run once on Linux against a local feed: check,
signed install, restart, tampered signature and offline all behaved (see "Last run" there);
macOS, Windows, the AppImage and the `.deb` path are still untried. Step 10 is half done:
`v0.2.0-beta.2` built on all four targets and produced a signed draft pre-release with a
complete `latest.json` (the first beta, beta.1, failed on rpm/msi version rules; macOS runners
were unavailable twice and needed a re-run of just those jobs). Nobody has installed the
artifacts or tried an update yet. Step 9 is not started; there is no beta channel yet. Decided: updater
files are hosted on this repo's GitHub releases (option A, the repo is public).
Open decisions are marked **Decide** and collected at the end.

### How to cut a release (works today)

```sh
scripts/release.sh 0.2.0-beta.1 --dry-run   # preview the changelog section
scripts/release.sh 0.2.0-beta.1             # bump, changelog, commit, tag, push
```

The tag starts `.github/workflows/release.yml`: it checks the version files against the tag,
runs the gate, builds Linux, macOS (arm64 and x86_64) and Windows installers, signs the
updater bundles and uploads everything to a **draft** release. Read the draft, then publish
it. A tag with a dash (`-beta.1`) becomes a pre-release, which the updater endpoint never
serves. Do the first run on a beta tag. The macOS and Windows jobs have never run: expect to
fix something on that first beta.

Signing key: `~/.tauri/octoloco.key` with its password in `~/.tauri/octoloco.key.password`;
both are also repo secrets (`TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`).
**Back the two files up outside this machine.** Because `createUpdaterArtifacts` is on, a local
`pnpm tauri build` needs those two variables set too.

## What exists today

- Version `0.1.0` is written in three places (`package.json`, `src-tauri/Cargo.toml`,
  `src-tauri/tauri.conf.json`) and edited by hand.
- CI (`.github/workflows/ci.yml`) runs `scripts/gate.sh` on Ubuntu only. Nothing builds installers.
- `bundle.targets` is `"all"`; icons exist; there is no signing and no updater.
- The repo `tomheller/octoloco` is **private**. A private repo's release assets cannot be
  downloaded by an updater without a token, and a token must never ship inside the app.
- The app needs `gh` and `git` on the user's machine; it does not bundle them.
- The database lives in the app data dir (`octoloco.db`); migrations run on start, forward only.
- Commits already follow conventional-commit style, so a changelog can be generated.

## 1. Versioning

- Semantic versioning, `0.y.z` until the first release you are happy to call stable.
- One source of truth: `src-tauri/tauri.conf.json`. A small script `scripts/set-version.mjs X.Y.Z`
  writes it to `package.json` and `Cargo.toml` (and refreshes `Cargo.lock`), and CI fails if the
  three disagree with the pushed tag.
- Tags are `vX.Y.Z`; pre-releases are `vX.Y.Z-beta.N`.

## 2. Release flow

1. Run `scripts/release.sh X.Y.Z`: checks a clean `main`, bumps the version, writes the
   changelog section from commits since the last tag (grouped `feat` / `fix` / other),
   commits `chore(release): vX.Y.Z`, tags, and pushes. Nothing publishes from a laptop.
2. The tag triggers `.github/workflows/release.yml`:
   - `gate` job: the same `scripts/gate.sh` as CI. Builds only start if it passes.
   - `build` matrix using `tauri-apps/tauri-action`, one job per target:
     Linux x86_64 (AppImage, deb), macOS arm64 and x86_64 (dmg and `.app.tar.gz`),
     Windows x86_64 (NSIS installer). The `rpm` and `msi` targets are left out on purpose: they reject
     pre-release versions like `0.2.0-beta.1` (found by the first beta run).
   - Each job signs its updater artifact and uploads installers to a **draft** GitHub release;
     the action also assembles `latest.json`.
3. You read the draft (changelog, assets), then publish it. Publishing is the only manual step,
   so a bad build can be thrown away before anyone's app sees it.

## 3. Signing

- **Updater signing (required by Tauri, cannot be turned off).** Generate a key pair once with
  `pnpm tauri signer generate`. The public key goes in `tauri.conf.json` under
  `plugins.updater.pubkey`; the private key and its password are CI secrets
  (`TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`). Back the private key up
  somewhere safe: **losing it means existing installs can never update again.**
- **Platform code signing (optional, later).** Without it macOS shows a Gatekeeper warning and
  Windows shows SmartScreen on first install; auto-updates still work. macOS needs an Apple
  Developer ID certificate plus notarization; Windows needs a code-signing certificate.
  Skip for a personal tool, add when other people install it.

## 4. Auto-update in the app

Plugins: `tauri-plugin-updater` and `tauri-plugin-process` (for the restart). Config:
`bundle.createUpdaterArtifacts: true`, `plugins.updater.pubkey`, `plugins.updater.endpoints`
(see hosting below), and the `updater:default` and `process:allow-restart` permissions in
`capabilities/default.json`.

Behaviour:

- **When it checks:** shortly after start, then every 24 hours, and on demand from Settings.
  Never while a sync, clone or worktree creation is running; it waits for the run to finish.
- **What the user sees:** a quiet banner under the title bar, "Octoloco 0.3.0 is available",
  with *What's new* (opens the release page), *Install update* and *Later*. While it installs
  the banner says so (no percentage yet); when done it offers *Restart now*. A failed install
  offers *Download from GitHub* and *Try again*; a failed signature check offers neither retry
  nor install. A failed automatic check is silent; a failed manual check is reported in
  Settings. The app is never blocked.
- **Settings gets an "About & updates" card:** current version, last checked time, a
  *Check for updates* button, an on/off switch for automatic checks, and a channel menu
  (Stable or Beta) using the new `Select`.
- **Never silent.** The app downloads only after the user chooses Update. Restart only when asked.
- **Linux:** the updater (plugin 2.14) replaces an AppImage in place, and can also install a
  `.deb` update by asking for administrator rights through `pkexec`, `zenity`/`kdialog`
  or `sudo`. Nobody has tried either yet. If an install fails the banner offers the GitHub
  download instead. **Decide** which Linux format to recommend; the AppImage needs no
  administrator rights.

Database safety on update:

- Before running a migration that changes the schema version, the database is copied (a
  consistent `VACUUM INTO` copy) to `octoloco.db.bak-schema-<old schema number>`; the newest two
  are kept. If the copy cannot be made, it is logged and the app still starts.
- A database from a newer schema is refused: a dialog explains it, the file is left untouched,
  and the app exits instead of risking corruption.
- A test opens a database from every schema version and checks it migrates to the same shape
  as a fresh one.

## 5. Where the update files live (decided: A)

The updater endpoint must be reachable without credentials.

| Option | How | Trade-off |
| --- | --- | --- |
| A. Make `tomheller/octoloco` public | Endpoint is `https://github.com/tomheller/octoloco/releases/latest/download/latest.json` | Simplest. Source becomes public. |
| B. Separate public repo `octoloco-releases` | The workflow uploads release assets there; source stays private | Keeps source private; one more repo and a cross-repo token for the workflow. |
| C. Object storage (S3, R2, GCS) behind a domain | The workflow syncs `latest.json` and installers | Full control, works for private source; costs money and setup. |

Recommendation: B if the source must stay private, otherwise A.

## 6. Channels

- Stable reads `latest.json`; Beta reads `beta.json` (assembled from `-beta.N` pre-releases).
- The channel is a Settings choice, stored locally; the endpoint is chosen at check time.
- Start with Stable only and add Beta when there is a reason to.

## 7. Rollback and yanking

- A bad release: unpublish it and re-point `latest.json` to the previous version
  (with option A or B, delete or edit the release assets; with C, overwrite the file).
- Because the app only offers *newer* versions, a rollback is shipped as a new patch version
  containing the revert. Keep a `scripts/yank.sh` that documents the steps.

## 8. Testing the updater before trusting it

- A local update server (any static file server) with a signed build of version N and a
  signed build of N+1; point a dev build's endpoint at it with an environment override.
- A manual checklist run on each OS before the first public release: fresh install, update from
  the previous version, update while a sync is running, offline check, tampered signature
  rejected, DB migration backup created.
- Unit tests for the scheduling rules (not while syncing, 24-hour cadence, off switch) with a
  fake clock, like the existing interval scheduler tests.

## 9. Build order

| Step | Work | Size |
| --- | --- | --- |
| 1 | Version script, release script, changelog generation, tag check in CI | small, **done** |
| 2 | Generate signing keys, store secrets, add `createUpdaterArtifacts` and pubkey | small, **done** |
| 3 | `release.yml`: gate, build matrix, draft release with `latest.json` | medium, **done** (untested) |
| 4 | Decide hosting (section 5) and set the endpoint | small, **done** (option A) |
| 5 | Updater plugin, scheduler (check on start and daily, not while syncing), banner UI | medium, **done** |
| 6 | Settings "About & updates" card and channel menu | small, **done** (card only; the channel menu waits for a beta channel) |
| 7 | Database backup before migration, downgrade refusal, migration tests | medium, **done** |
| 8 | Local update-server test and cross-OS manual checklist | medium, **done** on Linux; other OSes pending |
| 9 | Optional: macOS notarization and Windows signing | medium, needs paid certificates |
| 10 | First tagged release `v0.2.0` through the whole pipeline as a dry run on a beta tag | small, beta run **done**; installing and updating from it is not |

Steps 1 to 4 give you reproducible installers from a tag. Steps 5 to 8 add the in-app updater.
Step 10 should happen on a `-beta` tag first so a mistake cannot reach a stable install.

## Decide

1. ~~Hosting~~ decided: A.
2. **Platforms to ship:** Linux only, or also macOS and Windows? (Each adds CI time and, for
   non-Linux, a signing question.)
3. **Linux install format:** AppImage (updates without administrator rights) or deb (update needs `pkexec`)?
4. **Platform code signing:** skip for now, or budget for Apple and Windows certificates?
5. **Beta channel:** now, or later?
6. **Where the private signing key is backed up.**
