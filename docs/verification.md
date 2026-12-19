# Mandatory Feature Implementation, Testing & Verification Guide

This standard applies to every developer, agent and reviewer. Leave a PR in draft while any acceptance criterion is missing, broken or unverified. A green check is evidence for the cases it ran. A reviewer must still decide whether the implementation satisfies the complete issue.

## Before writing code

1. Search open and closed issues and PRs. Read the issue, tracker row, comments and linked contracts. Split the request into testable outcomes including limits, performance targets, failure states and privacy promises. Record an owner or dependency for any missing input. Never silently substitute a different model, local-only approximation or mock for a required integration.
2. Map the actual user entry point through components, state owners, Tauri registration, native services, storage, cancellation and shutdown. Check migrations, version and event compatibility, permissions, model downloads and both recording and transcription paths. Use the supported desktop implementation in `frontend/`. The Python archive is outside the production path.
3. Reproduce a defect on the base revision using synthetic data. Save the smallest failing example, expected result and actual result. For new behavior, write an executable acceptance example before implementation. Identify adjacent features that could regress.

## Required for every feature and fix

| Evidence | Minimum standard |
| --- | --- |
| Scope | Map **every** criterion to the implementation path, an executable test or reproducible manual step, an observed result and a pass, fail or blocked decision. Get scope changes agreed explicitly. |
| Unit tests | Exercise behavior, boundary values and at least one negative case. Assert exact values, identities, ordering or invariants. Check absence of unintended writes, duplicate sends and leaked data. |
| Integration and contracts | Cross a real component or service boundary. Check the caller's argument names, response shape, errors and downstream state. Include invalid and legacy input. Exercise real persistence or transport wherever the feature depends on it. |
| End to end | Drive the shipped entry point through a visible result in the desktop app. Check cancellation, retry and persistence after reopening where relevant. A component preview, isolated server or mocked invoke cannot establish desktop behavior. |
| Regression | Show a failure before the repair and success afterward. For new work, perturb an expected output or remove a critical step in a disposable checkout and demonstrate that the test detects it. Restore the implementation and rerun. Keep the test. |
| Safety and resources | Identify trust boundaries, secret and privacy exposure, dependencies, resource bounds, timeout and cleanup behavior. Test malformed inputs and denied operations. Verify that errors surface safely. Record the affected platform, workload and an observable resource bound. |
| Quality | Run the locked build, formatting, lint, static analysis, active tests, security scans and coverage checks below. Inspect uncovered branches and add tests for risky decisions. Avoid lowering a floor or averaging away an uncovered critical path. |
| Review | Inspect the final diff for unreachable controls, stubs, fabricated success, hardcoded examples, unused handlers, test-only implementations and permissive fallbacks. Verify documentation, links and commands against a fresh setup. Recheck the latest merged base and exact head after conflict resolution. |

An assertion such as “returned something” misses a wrong meeting, a stale payload or a mislabeled speaker. Compare distinct inputs and outputs and test that changing one can fail the assertion. Use deterministic fakes only at declared external boundaries. Pair each fake with contract validation and record what it cannot establish. Never disable tests, silently filter suites, replace failures with warnings, turn off a scanner, or weaken an assertion to obtain a pass.

### Preserve existing regressions

The [test inventory](../.github/quality/expected-tests.json) lists required passing Rust, Bun and Node cases by name. A replacement test with a different name cannot compensate for a missing regression. When adding an acceptance test, record its stable identifier in the inventory. Exercise the exact CI command, including its filters and report checks. Cargo accepts one positional test filter. For multiple filters use `cargo test --locked -p meetily --lib -- first_filter second_filter --test-threads=1` and verify that every intended case actually ran. A zero-case result fails verification.

Put frontend regression cases in `frontend/tests/` with a `.test` or `.spec` filename and a supported JavaScript or TypeScript extension. The Bun runner and the evidence check share this discovery rule. Put native assertions in test modules compiled by the desktop library or helper binary under `frontend/src-tauri/src/` or `llama-helper/src/`. A fixture, an unrelated test directory or a standalone Cargo integration test outside these targets cannot satisfy the automated requirement on its own. If a different runner is necessary, add it and its failure controls to CI and obtain independent review. The reviewer must still confirm that the new case ran and would fail on the defective implementation.

Treat test renames, expected-value edits, fixture changes, inserted early returns, test configuration, vendored source, build scripts, manifests, lockfiles, workflow edits and coverage floors as changes to the verification contract. Supply a before-and-after failure demonstration and obtain independent review of the submitted commit. Never delete an inventory entry to make a failure disappear.

### Required real-model checks

Keep the default Rust suite usable offline. When a test needs separate weights, declare a dedicated Cargo feature with a name ending in `-model-tests` in the desktop manifest. In the test module place `#[cfg(feature = "speech-model-tests")]` immediately before `#[test]` and the test function, using the actual feature name. Never mark a new regression ignored. Provide the corresponding `scripts/verify-speech.sh` for this example. It must verify every weight and fixture against pinned hashes, enable the feature, invoke the real decoder, fail on errors and require the named cases with zero skips. Document the offline fixture directory. Keep all model weights and private data out of Git.

Run `python3 .github/quality/native.py` to execute the full suite and each declared model build. The runner checks the reported names independently of the script. Missing commands, undeclared cases, empty features and missing or ignored cases fail verification. Review changes to both the feature declarations and their test code. A new model integration also needs the ordinary unit, error and compatibility tests.

## Additional checks by feature

| When affected | Required evidence |
| --- | --- |
| UI and navigation | Open the actual page and modal, test loading, empty, error, keyboard and cancellation paths, then verify the rendered outcome. Exercise later pages and re-entry. |
| Storage, migrations and search | Install fresh and upgrade a populated previous database. Test replacement, deletion, malformed rows, transaction failure, cross-meeting isolation, pagination, source identity and backup/privacy exclusions. Inspect the query plan and test realistic scale. |
| API, exports, events and network | Test schema, encoding, invalid or extra fields, version compatibility, redirects, TLS, timeout, duplicate delivery, retries, secret redaction and the receiving side. Test exact preview-to-send equality, including empty edits. Use a controlled endpoint. |
| Audio, ML and hardware | Check missing channels, rate conversion, silence, near-end speech during playback, drift, short tails, flush, cancellation and both outputs. Verify model identity and checksum. Use positive, confusing and unrelated samples. Report device, model, corpus provenance, metric definition, baseline and observed distribution. Frame CPU time cannot establish end-to-end latency. A few synthetic clips cannot establish DER or WER. |
| Concurrent state | Force overlap using barriers or controlled ordering. Test stale cursors, repeated stop, late completions, simultaneous saves, lock release and disable/delete during work. Assert exactly-once effects or explicit rejection. Use a supported sanitizer or race detector when touching unsafe shared memory. |
| Security or dependencies | Review new advisories, capabilities, URLs, path traversal, consent, revocation, encryption, injection and log contents. Check lockfile provenance, supported minimum versions, licenses and native SDK availability. Reproduce on affected OS and architectures. |
| Performance or compatibility | Compare representative cold and warm runs against the base on the same machine. Report units, sample count, tail latency, memory, CPU or disk and the acceptance budget. Verify existing settings, old data and older callers. Run affected platform builds and sign or publish only through the authorized release process. |
| CI, docs or policy only | Lint workflows, exercise pass and intentional failure cases, verify local and remote links and run documented commands. Explain why product-only scenarios do not apply. Repository checks still run. |

## Local verification

Use the pinned tools in [Core CI](../.github/workflows/pr-main-check.yml) and follow [native setup and sidecar preparation](BUILDING.md#first-run-sidecar-setup). Run from the repository root on Linux with Python 3.11+, Git, Node 20.20.0, pnpm 9.15.9, Bun 1.3.14, Rust 1.99.1, FFmpeg, ONNX Runtime 1.22, Xvfb, D-Bus, OpenSSL, PulseAudio with pactl, eSpeak NG and the Tauri build libraries. The native runner uses temporary virtual sinks, a synthetic input and generated speech. It leaves the macOS hardware detector for a real device run. Use a clean worktree, a fetched base and staged changes or a local commit for diff checks.

Some clones with Git LFS installed stop on an unavailable vendored Silero WAV. To reproduce Core CI's checkout for the application and helper, use `GIT_LFS_SKIP_SMUDGE=1 git clone https://github.com/Planeshiffhter/meet.git`. This leaves the vendor's external test WAVs as pointers. The following tests use their own synthetic audio. If changing vendored Silero itself, obtain the original hash-verified fixtures and run the affected vendor tests before claiming that path is verified.

```bash
git fetch origin main
git diff --check origin/main
rustup component add rustfmt clippy
python3 -m pip install PyYAML==6.0.3
pnpm --dir frontend install --frozen-lockfile
python3 -m unittest discover -s .github/quality -p 'test_*.py'
python3 .github/quality/check.py origin/main
python3 .github/quality/frontend.py
pnpm --dir frontend exec tsc --noEmit
pnpm --dir frontend run build
node .github/quality/portability.cjs
cargo build --locked -p llama-helper
mkdir -p frontend/src-tauri/binaries
cp target/debug/llama-helper frontend/src-tauri/binaries/llama-helper-x86_64-unknown-linux-gnu
cargo clippy --locked --workspace --all-targets --no-deps -- -D clippy::correctness
python3 .github/quality/native.py
cargo build --locked -p meetily --bin meetily
xvfb-run -a dbus-run-session -- python3 .github/quality/desktop.py
```

For workflow and security checks, use the same tools and scope as CI. The dependency scan needs network access. Stage new manifests and lockfiles before running it. It checks new package versions in every tracked `Cargo.lock`, `pnpm-lock.yaml` and exactly pinned `requirements.txt`, including separate vendor builds. An unreadable or malformed inventory fails the scan. For the interactive desktop pass use `pnpm --dir frontend run tauri:dev` after closing the automated app.

```bash
tools_dir=$(mktemp -d)
bash .github/quality/tools.sh "$tools_dir"
"$tools_dir/actionlint" -shellcheck='' -pyflakes='' .github/workflows/*.yml
"$tools_dir/gitleaks" git --redact --log-opts="origin/main..HEAD" .
python3 .github/quality/advisories.py origin/main
```

## Maintaining the guide

When policy changes, keep the two contributor summaries identical and update this guide and the PR template together. From the reviewed commit, run `python3 .github/quality/guide.py --render "$(git rev-parse HEAD)"` to print the exact issue body with permanent links. A maintainer updates the existing pinned issue #12. Run `python3 .github/quality/guide.py` to verify its title, content, status and pin. The main push workflow also checks them. The renderer never publishes or edits an issue.

## Checking enforcement

A repository administrator verifies the effective GitHub settings with `python3 .github/quality/protection.py Planeshiffhter/meet`. This read-only check must report success before describing the branch as protected. Also inspect bypass actors, review dismissal and the merge button on a deliberately failing PR. See the [activation procedure](quality-audit.md#operating-the-controls).

## Merge decision

Use the [mandatory PR checklist](../.github/pull_request_template.md). Include exact commands, environment, expected and observed results, redacted logs or screenshots, skipped tests with reasons, residual risk and rollback notes. A missing dependency, hardware result, contract, approval or performance target remains a blocker when the issue requires it. Keep private meeting data, credentials and recordings out of issues, logs and fixtures.

A reviewer must trace the submitted evidence to the actual change and independently exercise the acceptance path. Require all mandatory statuses on the latest revision, review test and workflow edits, resolve feedback, then merge only with authorization. Close a completed standalone issue. Check just the completed feature on a tracker and leave the tracker open. Update this guide, its linked issue and both contributor entry points together when policy changes.
