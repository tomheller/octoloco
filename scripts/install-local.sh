#!/usr/bin/env bash
# Builds the release app and makes it this user's "Octoloco" (Linux):
#   ~/.local/bin/octoloco                 symlink to the release binary
#   ~/.local/share/applications/...       launcher entry with the icon
# Run it again after a change you want in the installed app: pnpm install:local
# The installed app shares its data with `pnpm tauri dev`, so do not run both.
#
# Usage: scripts/install-local.sh [--link-only]
#   --link-only  skips the build and links the release binary already there.
set -euo pipefail

build=1
case "${1:-}" in
  "") ;;
  --link-only) build=0 ;;
  *) echo "usage: $0 [--link-only]" >&2; exit 2 ;;
esac

[ "$(uname -s)" = Linux ] || { echo "install:local is for Linux only" >&2; exit 1; }

cd "$(dirname "$0")/.."
root="$(pwd)"
bin="$root/src-tauri/target/release/octoloco"
data="${XDG_DATA_HOME:-$HOME/.local/share}"

if [ "$build" = 1 ]; then
  pnpm tauri build --no-bundle
fi
[ -x "$bin" ] || { echo "No release binary at $bin (run without --link-only)" >&2; exit 1; }

mkdir -p "$HOME/.local/bin" "$data/applications" "$data/icons/hicolor/512x512/apps"
ln -sfn "$bin" "$HOME/.local/bin/octoloco"
cp "$root/src-tauri/icons/icon.png" "$data/icons/hicolor/512x512/apps/octoloco.png"
cat > "$data/applications/octoloco.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Octoloco
Comment=Read-only GitHub pull request inbox
Exec="$HOME/.local/bin/octoloco"
Icon=octoloco
Terminal=false
Categories=Development;
StartupWMClass=octoloco
DESKTOP
if command -v update-desktop-database >/dev/null; then
  update-desktop-database "$data/applications" || true
fi
if command -v gtk-update-icon-cache >/dev/null; then
  gtk-update-icon-cache -q -t "$data/icons/hicolor" 2>/dev/null || true
fi

echo "Installed: $HOME/.local/bin/octoloco -> $bin"
git log -1 --format='Commit: %h %s' 2>/dev/null || true
