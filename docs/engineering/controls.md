# Security, Tenant Isolation & Cryptographic Controls

- **Zero Spoofable Headers:** Raw identity/role headers (`x-tenant-id`, `x-actor-id`, `x-actor-roles`, `x-actor-permissions`) are strictly forbidden as trust sources and rejected by `scripts/ci/verify-pr-evidence.mjs`.
- **Fail-Closed Auth (`meet-auth-guard`):** Every production endpoint requires a verified DB-backed API key (`X-API-Key` / `Authorization: Bearer mk_live_...`) hashed with SHA-256 or a verified HMAC-SHA256 session token (`Authorization: Bearer meet_sess_v1...`).
- **Validated Runtime Secrets:** `MEET_SIGNING_SECRET` must be >= 32 bytes and non-placeholder. Missing or weak secrets fail startup immediately.
- **No-Store Security Headers:** All auth failures and sensitive responses emit `Cache-Control: no-store, no-cache, must-revalidate` and `X-Content-Type-Options: nosniff`.
