# Meet Engineering Verification Standard

Every pull request and production batch for `Planeshiffhter/meet` MUST satisfy all 4 production layers before merge:

1. **Persistence Layer:** Real SQLite WAL (`PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;`) migrations (`IF NOT EXISTS`, composite tenant-scoped indexes, `ON DELETE CASCADE`) and live `sqlx::SqlitePool` repository classes. Zero volatile in-memory `HashMap` runtime adapters in production routes.
2. **Domain & Cryptography Layer:** Complete domain logic with real cryptography only (`ring::aead::AES_256_GCM`, `hmac::Hmac<Sha256>`, `sha2::Sha256`, `subtle::ConstantTimeEq`). Zero FNV-1a, MD5, or hardcoded signing secrets.
3. **Auth, Routing & Resilience Layer:** Centralized fail-closed `meet-auth-guard` verifying DB-backed SHA-256 API keys or HMAC-SHA256 signed session tokens from validated `MEET_SIGNING_SECRET`. Dedicated validated REST/SSE route per feature plus exact roadmap slug aliases. Returns `401`/`403` with `Cache-Control: no-store`.
4. **Interactive Frontend & Automated Verification Layer:** Mounted Next.js interactive CRUD page under `frontend/src/app/` wired via authenticated `fetch()`, plus positive and negative automated tests emitting a non-empty JSON report (`failed === 0`, `skipped === 0`) validated by `scripts/ci/verify-pr-evidence.mjs`.

See [Meet Operations](operations.md) for the local host, credentials, migrations, replay and recovery.
