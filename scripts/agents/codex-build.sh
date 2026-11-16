#!/usr/bin/env bash
# Build one item headlessly with Codex. Used as: pullboard run --agent-mid scripts/agents/codex-build.sh
# Pullboard sets PULLBOARD_PACK (a file: the bar, cited rows, brief, files), PULLBOARD_ITEM, PULLBOARD_ATTEMPT.
set -euo pipefail
exec codex exec --sandbox workspace-write --skip-git-repo-check -C "$PWD" \
  "You are building pullboard item #${PULLBOARD_ITEM} (attempt ${PULLBOARD_ATTEMPT}). Follow AGENTS.md and DOCTRINE.md. Edit only files in your lane. Do not run git commit or pullboard commands; Pullboard commits and submits. Context pack follows.

$(cat "$PULLBOARD_PACK")"
