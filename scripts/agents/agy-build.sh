#!/usr/bin/env bash
# Build one small item headlessly with agy. Used as: pullboard run --agent-light scripts/agents/agy-build.sh
set -euo pipefail
exec agy --print --mode auto --model "${AGY_MODEL:-gemini-3.8-flash-high}" \
  "You are building pullboard item #${PULLBOARD_ITEM} (attempt ${PULLBOARD_ATTEMPT}). Follow AGENTS.md and DOCTRINE.md. Edit only files in your lane. Do not run git commit or pullboard commands; Pullboard commits and submits. Context pack follows.

$(cat "$PULLBOARD_PACK")"
