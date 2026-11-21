#!/usr/bin/env bash
# N5: builds the Linux packages (AppImage and deb) with the Tauri bundler and
# checks them: both files exist and are non-empty, and the deb lists the app
# binary and a desktop entry. Ends with a PASS line, or exits non-zero.
#
# Usage: scripts/linux-packages.sh [--clean]
#   --clean  removes src-tauri/target/release/bundle after the checks pass.
set -euo pipefail

clean=0
case "${1:-}" in
  "") ;;
  --clean) clean=1 ;;
  *) echo "usage: $0 [--clean]" >&2; exit 2 ;;
esac

# Run from the repo root, wherever the script is called from.
cd "$(dirname "$0")/.."

# Runner jobs get a private HOME and a minimal PATH, but rustup and cargo keep
# their toolchains and caches under $HOME. Point them at the account's real home.
real_home=$(getent passwd "$(id -u)" | cut -d: -f6 || true)
if [ -n "$real_home" ] && [ -d "$real_home/.rustup" ]; then
  export RUSTUP_HOME="${RUSTUP_HOME:-$real_home/.rustup}"
  export CARGO_HOME="${CARGO_HOME:-$real_home/.cargo}"
  case ":$PATH:" in
    *":$CARGO_HOME/bin:"*) ;;
    *) export PATH="$CARGO_HOME/bin:$PATH" ;;
  esac
fi

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

bundle=src-tauri/target/release/bundle

# 1. Build. set -e stops here if the bundler exits non-zero.
echo "== pnpm tauri build --bundles appimage,deb"
pnpm tauri build --bundles appimage,deb
echo "bundler exit: 0"

# 2. Exactly one non-empty AppImage and one non-empty deb.
only_file() {
  local dir=$1 ext=$2
  local found=()
  shopt -s nullglob
  found=("$dir"/*."$ext")
  shopt -u nullglob
  [ "${#found[@]}" -eq 1 ] || fail "expected one .$ext in $dir, found ${#found[@]}"
  [ -s "${found[0]}" ] || fail "${found[0]} is empty"
  printf '%s\n' "${found[0]}"
}
appimage=$(only_file "$bundle/appimage" AppImage)
deb=$(only_file "$bundle/deb" deb)

# 3. The deb lists the app binary and a desktop entry.
echo "== dpkg-deb -c $deb"
listing=$(dpkg-deb -c "$deb")
printf '%s\n' "$listing"
grep -Eq '[[:space:]]\.?/?usr/bin/octoloco$' <<<"$listing" \
  || fail "$deb does not list usr/bin/octoloco"
grep -Eq '[[:space:]]\.?/?usr/share/applications/[^/]+\.desktop$' <<<"$listing" \
  || fail "$deb does not list a desktop entry under usr/share/applications"

# 4. Sizes and checksums.
echo "== artifacts"
for f in "$appimage" "$deb"; do
  printf '%s  %s bytes  sha256 %s\n' "$f" "$(stat -c %s "$f")" "$(sha256sum "$f" | cut -d' ' -f1)"
done

if [ "$clean" -eq 1 ]; then
  rm -rf "$bundle"
  echo "removed $bundle"
fi

echo "PASS: AppImage and deb built; the deb lists usr/bin/octoloco and a desktop entry"
