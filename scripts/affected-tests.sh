#!/usr/bin/env bash
# Run the named test files. Pullboard's "affectedTests" command: it appends the
# file paths as arguments. Rust files run through a name-filtered cargo test and
# a rustfmt check; web files run through vitest. Never runs a whole suite.
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$root"

# Runner jobs use a private HOME; point rustup and cargo at the account's real one.
real_home=$(getent passwd "$(id -u)" | cut -d: -f6 || true)
if [ -n "$real_home" ] && [ -d "$real_home/.rustup" ]; then
  export RUSTUP_HOME="${RUSTUP_HOME:-$real_home/.rustup}"
  export CARGO_HOME="${CARGO_HOME:-$real_home/.cargo}"
  case ":$PATH:" in
    *":$CARGO_HOME/bin:"*) ;;
    *) export PATH="$CARGO_HOME/bin:$PATH" ;;
  esac
fi

rs_files=()
web_files=()
for f in "$@"; do
  f="${f#./}"
  case "$f" in
    src-tauri/*.rs) rs_files+=("$f") ;;
    src/*.ts|src/*.svelte|src/*.js) web_files+=("$f") ;;
    *) echo "affected-tests: no runner for $f" >&2; exit 2 ;;
  esac
done

status=0

if [ "${#rs_files[@]}" -gt 0 ]; then
  # Formatting first: a file that fails rustfmt fails the gate too.
  rustfmt --edition 2024 --check "${rs_files[@]}" || status=1
  # cargo filters match on the module path, so the file stem selects its tests.
  filters=()
  for f in "${rs_files[@]}"; do
    stem=$(basename "$f" .rs)
    case "$stem" in mod|lib|main) continue ;; esac
    filters+=("$stem")
  done
  if [ "${#filters[@]}" -gt 0 ]; then
    (cd src-tauri && cargo test --lib "${filters[@]}") || status=1
  fi
fi

if [ "${#web_files[@]}" -gt 0 ]; then
  # Same install guard as gate.sh: runner checkouts start without node_modules.
  if [ ! -d node_modules ] || ! cmp -s pnpm-lock.yaml node_modules/.pnpm/lock.yaml; then
    pnpm install --frozen-lockfile --prefer-offline --config.confirm-modules-purge=false
  fi
  pnpm exec vitest run "${web_files[@]}" || status=1
fi

exit "$status"
