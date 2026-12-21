## Summary
Part of #6

- Describe the exact features implemented and files touched.

## Verification
- [ ] `cargo fmt -p <crate> -- --check`
- [ ] `cargo clippy --locked -p <crate> --all-targets -- -D warnings`
- [ ] `cargo test --locked -p <crate> --all-targets`
- [ ] `node scripts/ci/verify-pr-evidence.mjs` (`PASSED`)

## Negative Cases
- Unauthenticated or spoofed-header requests return `401 Unauthorized` with `Cache-Control: no-store`.
- Cross-tenant or insufficient-role requests return `403 Forbidden`.
- Version mismatch returns `409 Conflict`; rate-limit exceeded returns `429 Too Many Requests`.

## Rollback Plan
- Revert this PR commit; SQLite migrations are strictly additive (`IF NOT EXISTS`).
