# Doctrine

Our house rules for agentic development.

Inherits Pullboard standard doctrine version 1.

## W · Writing

## C · Code

- C1 [approved, must] Read-only against GitHub, always. Any new `gh` call is added to the allow-list with a test. | gate: src-tauri/src/gh/client_tests.rs
- C2 [approved, must] Rust: `cargo fmt`, `cargo clippy -D warnings`, no `unwrap()` outside tests, errors via a typed enum. | gate: scripts/gate.sh
- C3 [approved, must] IPC types are generated (tauri-specta); never hand-write duplicates. | gate: src/lib/bindings.ts

## T · Tests

- T1 [approved, must] Every behavior in the inbox engine has a table-driven test; no logic in Svelte components that belongs in Rust. | gate: src-tauri/src/inbox/derive_tests.rs

## P · Git and the gate

- P1 [approved, must] Small commits citing spec rows, e.g. `feat(gh): allowlist [R1]`. | gate: review
- P2 [approved, must] Do not use `--no-verify`. | gate: review

## D · Dependencies

## S · Security and data

- SEC1 [approved, must] Fixtures are sanitized; never commit tokens or private repo content. | gate: review

## RG · Rigor proposals
- RG2651 [approved, aim] Review how to prevent repeated "refusal:INSUFFICIENT_EVIDENCE" (#4, #9). No remedy or red/green proof has been established. Source: rigor-auto:%7B%22version%22%3A1%2C%22unproved%22%3Atrue%2C%22key%22%3A%22refusal%3AINSUFFICIENT_EVIDENCE%22%2C%22evidence%22%3A%7B%22items%22%3A%5B%7B%22id%22%3A4%2C%22commits%22%3A%5B%22d188f2ba5165ff4516848cdb9c7f3032523844cd%22%5D%7D%2C%7B%22id%22%3A9%2C%22commits%22%3A%5B%229de5bfbd5fda977fd16e7389aebc161ffc1fb610%22%5D%7D%5D%2C%22occurrences%22%3A2%2C%22neverAgain%22%3Afalse%2C%22events%22%3A%5B175%2C265%5D%7D%7D | gate: review
- RG2891 [approved, aim] Review how to prevent repeated "refusal:BEHAVIOR_MISMATCH" (#3, #10). No remedy or red/green proof has been established. Source: rigor-auto:%7B%22version%22%3A1%2C%22unproved%22%3Atrue%2C%22key%22%3A%22refusal%3ABEHAVIOR_MISMATCH%22%2C%22evidence%22%3A%7B%22items%22%3A%5B%7B%22id%22%3A3%2C%22commits%22%3A%5B%22e2cf94956830981e30082d298cce5e912afed8d0%22%5D%7D%2C%7B%22id%22%3A10%2C%22commits%22%3A%5B%222eac4723194a3a7508a9cb9481b55be2aa1ebedd%22%5D%7D%5D%2C%22occurrences%22%3A2%2C%22neverAgain%22%3Afalse%2C%22events%22%3A%5B162%2C289%5D%7D%7D | gate: review
- RG42881 [approved, aim] Consider splitting "src-tauri/src/git/mod.rs" into independently owned modules (for example, one module per command). It caused 2 conflict reopens and 0 conflict holds across items #85, #86 in 14 days; review the architecture before deciding. Source: rigor-auto:%7B%22version%22%3A1%2C%22unproved%22%3Atrue%2C%22key%22%3A%22conflict%3Asrc-tauri%2Fsrc%2Fgit%2Fmod.rs%22%2C%22evidence%22%3A%7B%22items%22%3A%5B%7B%22id%22%3A85%2C%22commits%22%3A%5B%5D%7D%2C%7B%22id%22%3A86%2C%22commits%22%3A%5B%5D%7D%5D%2C%22occurrences%22%3A2%2C%22neverAgain%22%3Afalse%2C%22events%22%3A%5B4274%2C4288%5D%7D%7D | gate: review
