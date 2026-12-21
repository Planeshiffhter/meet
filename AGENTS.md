# Standing Agent & Contributor Engineering Rules (`Planeshiffhter/meet`)

1. Always verify live open issues (`#3`, `#6`, `#7`, `#12`) and open PRs before starting any batch.
2. Never use `Closes #3`, `Closes #6`, `Closes #7`, or `Closes #12` — always use `Part of #<tracker> (<FEATURE_IDs>)`.
3. Every batch implements EXACTLY 5 features at 100% 4-layer production depth:
   - Real SQLite WAL migrations + `sqlx::SqlitePool` repositories (no in-memory Map adapters).
   - Real `meet-auth-guard` DB API key + HMAC-SHA256 session verification + validated `MEET_SIGNING_SECRET`.
   - Dedicated validated REST & SSE routes per feature + exact roadmap slug aliases.
   - Mounted interactive Next.js CRUD UI page in `frontend/src/app/` wired via authenticated `fetch()`.
4. All commits must pass `cargo fmt -p <crate> -- --check`, `cargo clippy --locked -p <crate> --all-targets -- -D warnings`, `cargo test --locked -p <crate> --all-targets`, and `node scripts/ci/verify-pr-evidence.mjs` (`PASSED`).
