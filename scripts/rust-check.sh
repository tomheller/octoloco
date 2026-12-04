#!/usr/bin/env bash
# Run a command with the Rust toolchain resolved from the account's real home,
# so it works even when HOME points at a private (empty) directory.
set -euo pipefail

real_home=$(getent passwd "$(id -u)" | cut -d: -f6)

if [ -d "$real_home/.rustup" ]; then
  export RUSTUP_HOME="${RUSTUP_HOME:-$real_home/.rustup}"
  export CARGO_HOME="${CARGO_HOME:-$real_home/.cargo}"
fi
if [ -n "${CARGO_HOME:-}" ]; then
  export PATH="$CARGO_HOME/bin:$PATH"
elif [ -d "$real_home/.cargo/bin" ]; then
  export PATH="$real_home/.cargo/bin:$PATH"
fi

exec "$@"
