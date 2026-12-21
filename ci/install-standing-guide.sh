#!/usr/bin/env bash
set -euo pipefail
REPO="${1:-Planeshiffhter/meet}"
gh issue comment 12 --repo "${REPO}" --body-file ci/standing-guide-issue.md
echo "Posted standing guide sync comment to ${REPO}#12"
