# Doctrine

Our house rules for agentic development.



## W · Writing

## C · Code

- C1 [approved, must] Read-only against GitHub, except for a review the user submits, answering, resolving or reopening a review thread, a general comment, and asking a reviewer of the user's own PR again (R5). Nothing else writes, and nothing writes without that click. Any new `gh` call is added to the allow-list with a test. | gate: src-tauri/src/gh/client_tests.rs
- C2 [approved, must] Rust: `cargo fmt`, `cargo clippy -D warnings`, no `unwrap()` outside tests, errors via a typed enum. | gate: scripts/gate.sh
- C3 [approved, must] IPC types are generated (tauri-specta); never hand-write duplicates. | gate: src/lib/bindings.ts
- C4 [approved, must] No AI in the app (K8), and no MCP tool that sends: the tools read, and stage comments on this machine for the user to check. `src-tauri/src/mcp` never uses `gh`. | gate: src-tauri/src/mcp/tools_tests.rs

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
- RG99611 [approved, aim] Consider splitting "src-tauri/src/lib.rs" into independently owned modules (for example, one module per command). It caused 2 conflict reopens and 0 conflict holds across items #134, #191 in 14 days; review the architecture before deciding. Source: rigor-auto:%7B%22version%22%3A1%2C%22unproved%22%3Atrue%2C%22key%22%3A%22conflict%3Asrc-tauri%2Fsrc%2Flib.rs%22%2C%22evidence%22%3A%7B%22items%22%3A%5B%7B%22id%22%3A134%2C%22commits%22%3A%5B%5D%7D%2C%7B%22id%22%3A191%2C%22commits%22%3A%5B%5D%7D%5D%2C%22occurrences%22%3A2%2C%22neverAgain%22%3Afalse%2C%22events%22%3A%5B6588%2C9961%5D%7D%7D | gate: review
- RG99612 [approved, aim] Consider splitting "src/lib/bindings.ts" into independently owned modules (for example, one module per command). It caused 2 conflict reopens and 0 conflict holds across items #134, #191 in 14 days; review the architecture before deciding. Source: rigor-auto:%7B%22version%22%3A1%2C%22unproved%22%3Atrue%2C%22key%22%3A%22conflict%3Asrc%2Flib%2Fbindings.ts%22%2C%22evidence%22%3A%7B%22items%22%3A%5B%7B%22id%22%3A134%2C%22commits%22%3A%5B%5D%7D%2C%7B%22id%22%3A191%2C%22commits%22%3A%5B%5D%7D%5D%2C%22occurrences%22%3A2%2C%22neverAgain%22%3Afalse%2C%22events%22%3A%5B6588%2C9961%5D%7D%7D | gate: review
- RG103641 [approved, aim] Consider splitting "src-tauri/src/commands/mod.rs" into independently owned modules (for example, one module per command). It caused 2 conflict reopens and 0 conflict holds across items #191, #197 in 14 days; review the architecture before deciding. Source: rigor-auto:%7B%22version%22%3A1%2C%22unproved%22%3Atrue%2C%22key%22%3A%22conflict%3Asrc-tauri%2Fsrc%2Fcommands%2Fmod.rs%22%2C%22evidence%22%3A%7B%22items%22%3A%5B%7B%22id%22%3A191%2C%22commits%22%3A%5B%5D%7D%2C%7B%22id%22%3A197%2C%22commits%22%3A%5B%5D%7D%5D%2C%22occurrences%22%3A2%2C%22neverAgain%22%3Afalse%2C%22events%22%3A%5B10360%2C10364%5D%7D%7D | gate: review
- RG105141 [approved, aim] Review how to prevent repeated "refusal:OTHER" (#151, #197). No remedy or red/green proof has been established. Source: rigor-auto:%7B%22version%22%3A1%2C%22unproved%22%3Atrue%2C%22key%22%3A%22refusal%3AOTHER%22%2C%22evidence%22%3A%7B%22items%22%3A%5B%7B%22id%22%3A151%2C%22commits%22%3A%5B%2214929b296fc688594db2040c7ffcffb96eead0be%22%5D%7D%2C%7B%22id%22%3A197%2C%22commits%22%3A%5B%227736def3cbdfc7e4691f8c6798bb5fab128d2a78%22%5D%7D%5D%2C%22occurrences%22%3A2%2C%22neverAgain%22%3Afalse%2C%22events%22%3A%5B6900%2C10514%5D%7D%7D | gate: review

## DR · Rulings
- DR1 [approved, must] Tests touch nothing outside a temporary sandbox. Source: chat, 2026-12-03: person asked to approve standard rule PB7 | gate: review
