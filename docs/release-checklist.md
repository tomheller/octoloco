# Release checklist

Run this before the first public release, and again after any change to the updater, the
signing setup or the database migrations. Each item says what you should see.

## 1. Test the updater against a local server

You need two signed builds of different versions, on the OS you are testing. Both are built
with the signing key in the environment and an endpoint that points at your machine:

```sh
export TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/octoloco.key)"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat ~/.tauri/octoloco.key.password)"
CFG='{"plugins":{"updater":{"endpoints":["http://localhost:8765/latest.json"],"dangerousInsecureTransportProtocol":true}}}'

# Build N (the version people have). Install it.
node scripts/set-version.mjs 0.2.0 && pnpm tauri build --config "$CFG"

# Build N+1 (the update). Keep its bundle and .sig; do not install it.
node scripts/set-version.mjs 0.2.1 && pnpm tauri build --config "$CFG"

# Serve N+1.
mkdir -p /tmp/feed && cp <the 0.2.1 bundle> <the 0.2.1 bundle>.sig /tmp/feed/
node scripts/make-update-feed.mjs --version 0.2.1 --platform linux-x86_64 \
  --bundle /tmp/feed/<bundle file> --base http://localhost:8765 > /tmp/feed/latest.json
(cd /tmp/feed && python3 -m http.server 8765)
```

Platform names: `linux-x86_64`, `darwin-aarch64`, `darwin-x86_64`, `windows-x86_64`. The bundle
is the AppImage on Linux, the `.app.tar.gz` on macOS and the `.exe` on Windows. Afterwards put
the versions back with `git checkout package.json src-tauri`.

Then, in the installed 0.2.0:

- [ ] Settings → About & updates → **Check for updates** says version 0.2.1 is available, and
      the banner appears under the title bar.
- [ ] **What's new** opens the release page in the browser.
- [ ] **Install update** shows "Downloading and installing…", then "is installed. Restart".
- [ ] **Restart now** relaunches into 0.2.1 (About shows 0.2.1) and your inbox is intact.
- [ ] Update while a sync is running: the automatic check waits until the sync is done.
- [ ] Stop the server and press **Check for updates**: "Could not reach the release feed", no banner.
- [ ] Tamper with the feed (change one character of the signature in `latest.json`) and install:
      the banner says it could not be verified, and the app still runs 0.2.0.
- [ ] Switch off **Check automatically**, restart, wait a minute: no automatic check happens.

## 2. Database safety

- [ ] After the update, the data folder holds `octoloco.db.bak-schema-N` (only when the new
      version changed the schema) and the app opens normally.
- [ ] Start an older build against the newer database: a dialog says the data was written by a
      newer version, the file is unchanged, and the app exits.

## 3. The release pipeline (on a beta tag first)

- [ ] `scripts/release.sh X.Y.Z-beta.1 --dry-run` shows a sensible changelog section.
- [ ] `scripts/release.sh X.Y.Z-beta.1` pushes the tag; the Release workflow's gate passes.
- [ ] The four build jobs finish and a **draft** pre-release holds installers, `.sig` files and `latest.json`.
- [ ] Install each platform's artifact on a clean machine: it starts and shows the right version.
- [ ] Publishing the beta does **not** offer it to a stable install (the "latest" feed skips pre-releases).
- [ ] Only then: cut the stable tag and publish the draft; an installed older build finds it.

## 4. Per platform

- [ ] macOS: first launch warns about an unidentified developer (expected until the app is
      notarized); right-click → Open works.
- [ ] Windows: SmartScreen warns (expected until signed); "Run anyway" works.
- [ ] Linux AppImage: updates in place with no password prompt.
- [ ] Linux `.deb` and `.rpm`: check that the update asks for administrator rights and installs;
      if it fails, the banner offers the GitHub download. Also check that `latest.json` from
      the release lists an entry the package install can use.
