You are setting up Pullboard in this new repo (octoloco), a local-first Tauri 2 + Svelte 5 app that gets one developer to inbox zero on GitHub PRs. This session is SETUP ONLY: do not scaffold or write any application code.

Read first, in this order:
1. docs/pullboard-setup.md (the setup plan: pullboard.json, gate, SPEC rows, PRACTICE rules, items)
2. docs/implementation-plan.md (phases, hard rules)
3. docs/sync-design.md and docs/schema.sql (context for spec rows)

Steps:
1. Check prerequisites: `node --version` (needs >= 22.13), `git --version`, `gh auth status`. If Node is too old, stop and tell me.
2. If this is not a git repo, run `git init -b main`. Commit the existing docs/ and scripts/ as "docs: initial design docs".
3. Install Pullboard: `npm i -g pullboard`. Then read `pullboard --help`, `pullboard add --help`, and the repo docs (https://github.com/pullboard-dev/pullboard: docs/lifecycle.md, docs/api.md) so you use the real flags and formats. The setup doc was written from the README only, so where it disagrees with the tool, follow the tool and tell me what differed.
4. Run `chmod +x scripts/gate.sh`, then `pullboard init`.
5. Merge (do not overwrite) into the generated files:
   - pullboard.json: the `gate` and `lanes` from section 2 of the setup doc.
   - SPEC.md: the rows from section 4, all left as `draft`. Do NOT approve any row; approving is my decision.
   - PRACTICE.md: the rules from section 5.
   Keep everything `init` generated that doesn't conflict.
6. Run `pullboard spec check` and fix format problems in what you added.
7. File the initial items (section 6) with `pullboard add`, using the real flags. Declare dependencies in phase order if the CLI supports it. Then run `pullboard list` and show me the result.
8. Run `scripts/gate.sh` to confirm the gate passes in the pre-scaffold state.
9. Commit: `git add -A && git commit -m "chore: set up pullboard"`. Never use --no-verify.

Hard rules for this whole project (also encoded in the spec):
- The app is read-only against GitHub; never add anything that mutates remote state.
- Spawn gh/git with argument arrays, never shell strings. Never log tokens.
- Do not touch anything outside this repo.

When done, report: what you installed and its version, any place the tool differed from the setup doc, which SPEC rows I need to approve (list them with IDs), the item list, and the gate result. Then stop and wait for me. Do not start any item.
