#!/usr/bin/env bash
# Read-only research: scripts/agents/research.sh codex|agy "question". Prints findings; changes nothing.
set -euo pipefail
who=$1; shift
case "$who" in
  codex) exec codex exec --sandbox read-only --skip-git-repo-check -C "$PWD" "Research only, do not edit files. $*" ;;
  agy)   exec agy --print --mode plan --model "${AGY_MODEL:-gemini-3.8-flash-high}" "Research only, do not edit files. $*" ;;
  *) echo "usage: $0 codex|agy \"question\"" >&2; exit 2 ;;
esac
