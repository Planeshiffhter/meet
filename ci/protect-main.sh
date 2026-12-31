#!/usr/bin/env bash
set -euo pipefail
REPO="${1:-Planeshiffhter/meet}"
gh api --method PUT "repos/${REPO}/branches/main/protection" --input ci/main-rules.json
echo "Applied branch protection ruleset to ${REPO}:main"
