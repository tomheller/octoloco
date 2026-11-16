# Agent routing

| Route | Who builds | How |
|---|---|---|
| strong (default) | Claude Sonnet seats | `pullboard worktree <lane> --model claude-sonnet-5-5`, then the worker loop |
| mid | Codex | `pullboard run --agent-mid scripts/agents/codex-build.sh` from a lane worktree |
| light | agy (Gemini Flash) | `pullboard run --agent-light scripts/agents/agy-build.sh` from a lane worktree |
| verify | Claude Opus seats (`review` lane) | `pullboard worktree review --model claude-opus-5-5` |

- Coordinator sets a route when filing: `pullboard add ... --route light|mid`, or later `pullboard edit <id> --route mid`.
- `pullboard run` builds, runs the item's check, submits green work; after the last attempt (default 3) a red item is escalated one tier up.
- Research (read-only): `scripts/agents/research.sh codex|agy "question"`.
- Keep light/mid to well-specified items: a single lane, an exact bar, no design calls.
- Verifiers stay Claude so no agent verifies its own family's work.
