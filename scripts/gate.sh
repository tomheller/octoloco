#!/usr/bin/env bash
# Pullboard gate for Octoloco. Tolerant of the pre-scaffold state.
set -euo pipefail

if [ -f src-tauri/Cargo.toml ]; then
  (cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test)
fi

if [ -f package.json ]; then
  pnpm -s run --if-present check
  pnpm -s run --if-present test
fi
