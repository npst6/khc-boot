#!/usr/bin/env bash
set -euo pipefail
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

git config core.hooksPath .githooks
echo "[1/2] Enabled Git hooks at .githooks (auto-README on commit)."

if [ -d ".agents/skills" ]; then
  mkdir -p .claude/skills
  cp -R .agents/skills/. .claude/skills/
  echo "[2/2] Synced project skills from .agents/skills -> .claude/skills."
fi
echo "Done! All AI skills & hooks are ready."
