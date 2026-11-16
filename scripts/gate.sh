#!/usr/bin/env bash
# Pullboard gate for Octoloco. Tolerant of the pre-scaffold state.
set -euo pipefail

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

if [ -f src-tauri/Cargo.toml ]; then
  (cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test)
fi

if [ -f package.json ]; then
  # A clean checkout (runner job, CI) has no node_modules yet.
  if [ ! -d node_modules ]; then
    pnpm install --frozen-lockfile
  fi
  pnpm -s run --if-present check
  pnpm -s run --if-present test
fi
