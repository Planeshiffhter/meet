# Contributing to Planeshiffhter/meet

Please read `docs/engineering/verification.md`, `docs/engineering/controls.md`, and `AGENTS.md` before opening a pull request.

## Mandatory Pull Request Checklist
- Fill out all sections in `.github/pull_request_template.md` (`Summary`, `Verification`, `Negative Cases`, `Rollback Plan`).
- Reference tracker issues with `Part of #<issue>` (never `Closes` or `Fixes` on master trackers `#3`, `#6`, `#7`, `#12`).
- Ensure `Meet Policy` and `Meet Verification Gate` pass with zero warnings, zero skipped tests, and zero forbidden security patterns.
