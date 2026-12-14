#!/usr/bin/env bash
# Gate for Octoloco (run by CI). Tolerant of the pre-scaffold state.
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
  # Install when node_modules is missing (clean checkout, runner job, CI) or
  # was built from another lockfile: pnpm records the lockfile it installed
  # in node_modules/.pnpm/lock.yaml, and a merged change can add dependencies
  # to a tree that already has node_modules. An unchanged lockfile skips the
  # install entirely. confirmModulesPurge=false lets pnpm rebuild a
  # node_modules made under another store (runner jobs get a private HOME)
  # instead of aborting for want of a TTY.
  if [ ! -d node_modules ] || ! cmp -s pnpm-lock.yaml node_modules/.pnpm/lock.yaml; then
    pnpm install --frozen-lockfile --prefer-offline --config.confirm-modules-purge=false
  fi
  pnpm -s run --if-present check
  pnpm -s run --if-present test
fi
