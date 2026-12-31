# Meet Operations

## Scope and trust boundary

The loopback service stores named, acyclic pipeline definitions. It validates step names, edges and dependencies and returns the computed order. Saving a definition never starts an audio task. The hub discovers installed console pages at build time. A feature owner must register its authenticated application in the service before enabling its console. The base ships the pipeline API only.

Use a protected account and a private directory on a local filesystem. SQLite WAL requires shared local locking. Do not put this database on network storage. Restrict access to the operator. All SQLite data including names and definition bodies are sensitive. Never put meeting text, biometric inputs or secrets in definitions. Record responses are kept for idempotent retries until deletion. Ledger entries and event metadata survive deletion. Removing a row does not remove old backups. Define retention and access before rollout.

## Start, issue and revoke

Run these commands at the repository root in a private terminal. Use Rust 1.99.1, Node 20.20.0, pnpm 9.15.9 and tools in the [verification guide](../verification.md).

```sh
umask 077
mkdir -p "$HOME/.local/share/meet-ops"
export MEET_OPS_DB="$HOME/.local/share/meet-ops/operations.sqlite"
export MEET_SIGNING_SECRET_KEYCHAIN=meet-operations-active
cargo build --locked --release -p meet-ops-server
target/release/meet-ops-server issue team-a operator editor
target/release/meet-ops-server
```

Use a filesystem path for `MEET_OPS_DB`. In-memory databases and SQLite URI options are rejected. Provision a random key of at least 32 bytes before running the service. On Linux store a Secret Service entry with attributes `application=meet-ops` and `key=meet-operations-active`. On macOS use a generic password whose service is that label. The service reads the value through secret-tool or security. For a supervised environment inject `MEET_SIGNING_SECRET` from the secret manager instead of setting the keychain selector. Conflicting sources and missing credentials fail startup. Never commit values or pass them as process arguments.

The issue subcommand prints the raw API key once to standard output and its revocation ID to standard error. Transfer the key through a private channel. Choose reader for read-only access. The editor role can also write. Revoke using the same binary with the revoke subcommand and the issued ID. Operators with file access can issue keys without using the API. Keep the host and database isolated. The server does not provide an unauthenticated bootstrap endpoint.

Build the UI with `pnpm --dir frontend install --frozen-lockfile` and `pnpm --dir frontend run build`. Open Meet Operations from the desktop sidebar or serve the static export on 127.0.0.1 port 3118 with extensionless routes. The default API origin is http://127.0.0.1:3100. A separately deployed web UI may supply an HTTPS origin via NEXT_PUBLIC_MEET_OPS_API_URL at build time, with TLS and an explicit allowed origin at the proxy. The desktop webview allows the local service. Credentials live in the active view. Clear the session before changing workspaces.

## API and deployment checks

Send X-API-Key or one Authorization bearer credential. The primary route is `/api/v2/meet/pipelines` and the alias is `/api/v2/meet/ops-pipelines`. JSON bodies are limited to 64 KiB. POST a name and an edges array of step pairs with a unique Idempotency-Key. Retries require the same actor, tenant, feature and request bytes. Reusing the key after deletion, changing the actor or body, or replaying an unbound legacy key returns 409. GET lists the latest 100 records. GET, PATCH and DELETE accept a record ID as the last path component. PATCH requires expected_version and a complete payload. A stale version returns 409. GET on the stream suffix uses authenticated SSE with a recent 25-event window, durable replay after Last-Event-ID and reauthorization during streaming. Unknown or foreign cursors return 409. The client keeps 25 frames. New envelopes contain metadata only. Treat legacy event payloads as sensitive.

Back up with SQLite's online backup API before upgrading. Stop old writers, inspect existing data and rehearse restoration on an isolated host. Startup creates missing tables and indexes, adds nullable request hash and actor columns, and installs append-only ledger triggers. State, ledger, event and replay data commit together. Configure each process with the same local database. Admission uses a per-tenant bucket of 60 and refills at 5/s. Five recorded create failures in 30 seconds enter degraded mode for 30 seconds. A database outage surfaces as an error. The API does not imply any external provider succeeded.

For a planned key rotation set MEET_PREVIOUS_SIGNING_SECRET_KEYCHAIN or MEET_PREVIOUS_SIGNING_SECRET to the former key, change the active value and restart. Newly issued sessions include the active key ID. Retire the old verification key once the prior session lifetime expires. Pre-rotation tokens without an ID require the active key and may require reauthentication. API keys have separate revocation. Never reuse session rotation as an encryption key migration for feature data.

Run `cargo test --locked -p meet-ops-server --all-targets` for disk upgrade, injected SQL failures, concurrent retries, live TCP, tenant isolation and replay. For the browser smoke build the debug server with `cargo build --locked -p meet-ops-server`, build the UI and run `node scripts/ci/meet-ops-smoke.mjs` in a Playwright-equipped environment with Chromium. The test owns ports 3100 and 3118 and uses an ephemeral database. Set CHROMIUM_PATH for a system browser and MEET_EXPORT for a separate production export. Do not run it against a live operator session.

For rollback stop the service, disable access to the console and preserve a consistent snapshot of the failed version. Revert the deployment as a unit. Restore the rehearsed backup into a separate location and reconcile post-backup writes and revocations before switching over. Do not drop the ledger or erase event history.

## Integrating a feature PR

Each feature package can expose a standalone binary with the same credential, migration and HTTP lifecycle as the shared host. Have its library export a function returning `meet_ops_server::Registration` with its real specification, migration text, evaluator and an explicit decision on input retention. Call `meet_ops_server::run` with a slice of approved registrations from an async binary. Pass multiple registrations to serve them together. The registry validates route, table, prefix and feature collisions before applying module migrations. The base binary runs only the pipeline service. Bind one service per loopback port. Do not run a second server alongside it.

For an installed feature such as R10-F76, use the feature binary with `issue team-a operator R10-F76:editor`. A reader grant permits list, retrieval and event replay. Arbitrary administrator roles, pipeline credentials and wildcard permissions do not unlock scoped routes. Revocation terminates live access. Use an operator account with a private database directory. Set `retain_input` to false when the response must contain aggregates alone. This also applies to the retry response. Review the computed result and event metadata for sensitive information.

Before requesting review, demonstrate the original failure and the corrected behavior. Run the locked feature suite, strict Clippy, format check, production page and real HTTP journey. Test a reader, a scoped editor, an unrelated workspace, an expired or revoked credential, simultaneous retries, a lost connection, a stale edit and restart. Inspect the persisted state and event envelope. Include the measured workload, sample count, device and provider evidence appropriate to the feature. Keep any missing acceptance requirement explicit in the PR handoff.
