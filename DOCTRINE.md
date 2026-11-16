# Doctrine

Our house rules for agentic development.

Inherits Pullboard standard doctrine version 1.

## W · Writing

## C · Code

- C1 [draft, must] Read-only against GitHub, always. Any new `gh` call is added to the allow-list with a test.
- C2 [draft, must] Rust: `cargo fmt`, `cargo clippy -D warnings`, no `unwrap()` outside tests, errors via a typed enum.
- C3 [draft, must] IPC types are generated (tauri-specta); never hand-write duplicates.

## T · Tests

- T1 [draft, must] Every behavior in the inbox engine has a table-driven test; no logic in Svelte components that belongs in Rust.

## P · Git and the gate

- P1 [draft, must] Small commits citing spec rows, e.g. `feat(gh): allowlist [R1]`.
- P2 [draft, must] Do not use `--no-verify`.

## D · Dependencies

## S · Security and data

- SEC1 [draft, must] Fixtures are sanitized; never commit tokens or private repo content.
