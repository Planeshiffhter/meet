# Incident Response & Rollback Runbook

## Triage & Containment
1. Identify the affected tenant(s) and feature route (`GET/POST/PATCH/DELETE /api/v2/meet/<slug>`).
2. Inspect `meet_auth_audit_events` and per-feature SQLite WAL ledger tables for elevated `401`/`403`/`409`/`429` or degraded-mode transitions.
3. Enable per-tenant `[SES-2]` degraded-mode fallback if downstream ASR/model pools are unhealthy.

## Rollback Procedure
1. Revert the offending batch commit (`git revert <sha>`) without dropping additive SQLite tables.
2. Revoke any compromised API keys via `meet_auth_api_keys.revoked_at` and rotate `MEET_SIGNING_SECRET`.
3. Re-run `scripts/ci/verify-pr-evidence.mjs` and the full `cargo test --locked` suite prior to re-deployment.
