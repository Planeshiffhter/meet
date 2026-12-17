# Quality audit and verification boundaries

The audit compared the original feature branches with their tracker rows, inspected actual UI callers and native registration, and exercised isolated Linux desktop profiles using synthetic data. The comparison point for CI is [the former workflow](https://github.com/Planeshiffhter/meet/blob/0f11249e1dcafb867faae25e53ba6ec49c6124c7/.github/workflows/pr-main-check.yml). The findings describe observable gaps in code and tests. They do not infer what individual authors thought.

## What escaped review

| PR | Observation and diagnosis | Repair, regression evidence and remaining uncertainty |
| --- | --- | --- |
| [1](https://github.com/Planeshiffhter/meet/pull/1) | No reproducible export defect was found. The previous tests verified formatting and validation separately. A successful snapshot alone would miss a failed native save. | Checked the native save with synthetic HTML. Preserve the pagination, subtitle, filename and mail-injection tests. Check printing and the OS mail client on affected platforms before claiming compatibility. |
| [2](https://github.com/Planeshiffhter/meet/pull/2) | The studio worked in isolation, but comparing the complete roadmap row with the embedded registry exposed missing industry packs and defaults. A custom-template round trip could pass without either. | Added six templates, onboarding and settings selection, plus persistence and fallback tests. The desktop suite checks all three packs, prevents builtin overwrites and reopens a reordered copy. |
| [4](https://github.com/Planeshiffhter/meet/pull/4) | Working links to transcripts proved only one part of the search feature. Summary indexing, answering and citation validity required separate checks. Testing a source on page one could conceal a broken deep link. | Added SQLite FTS5, model-backed answers and validated citations. The migration test upgrades 10,000 rows, excludes private metadata, bounds query work and verifies replacement/deletion. The desktop suite checks a 59:59 source beyond 120 earlier rows, wrong-meeting rejection, summary links and missing-model fallback. The controlled model response used in review established transport and citation handling. It cannot measure answer quality. |
| [5](https://github.com/Planeshiffhter/meet/pull/5) | The empty result of a deliberately cleared editor fell back to old saved text. Testing a populated preview in isolation missed this privacy risk. A generic payload also failed the Slack-specific contract. | Test a populated edit followed by clearing it. Preserve explicit Slack host, schema, size and preview checks. A local TLS receiver records actual bytes and delivery count, returns 500 and attempts a redirect. Direct Notion and CRM integrations remain outside the evaluated mapping guide. |
| [8](https://github.com/Planeshiffhter/meet/pull/8) | Stationary synthetic echo passed but independent clocks dropped echo reduction to 20.3 dB at +100 ppm. The original test never varied the rate. | The draft resamples the private reference and tests both clock directions. Synthetic results were 46.0 and 46.1 dB. DTLN and physical end-to-end evidence remain missing. |
| [9](https://github.com/Planeshiffhter/meet/pull/9) | The profile UI was mounted in an unused settings container. Matching depended on visible pages. An unrelated synthetic voice scored 0.794 against a 0.75 threshold. One easy negative example could miss that. | The draft uses shared settings, selects eligible IDs across pages, rechecks consent, and rejects the confusing example at a provisional 0.85 threshold. The returning voice scored 0.901. This does not establish error rates, the specified ECAPA model or encrypted sharing. |
| [10](https://github.com/Planeshiffhter/meet/pull/10) | Normal close discarded pending PCM. Existing fixtures appended silence, so the tests never ended mid-speech. Pinned model tests also failed on a completed synthetic phrase at a score of 0.027 before and after the repair. | The draft adds an explicit finish command with cursor checks and an exact tail regression. A 12,803-sample stream ended once at 800 ms. Model accuracy, latency, cutoff targets and external intent integration remain open. |
| [11](https://github.com/Planeshiffhter/meet/pull/11) | The dictionary accepted longer phrases than the 16-token history could follow. Tokens representing a single space were dropped. Short combined-word examples missed both. | Two new draft tests failed on the old algorithm and passed after tracking supported depth and following boundaries without boosting spaces. Real decoder accuracy still requires the models and a labeled corpus. |

Draft-specific regressions live with the code on those branches. The full native runner discovers them when integrated. A new ignored model test requires an explicit review of its fixture, execution environment and skip policy. The original workflows on #9–#11 contained unquoted filters ending in a colon. Actionlint reproduced the YAML error on each original file. Quoting them restored real check runs. A missing run can only block merging when GitHub requires its status.

## Before and after

| Area | Previous checks | New enforcement in this change |
| --- | --- | --- |
| Requirements | Free-form evidence, advisory version warning | Structured criterion-by-criterion evidence, checked acknowledgments, matching app versions and independent review of protected changes |
| Tests | Isolated frontend files and three Rust filters | Discover frontend tests, run the standalone check and full application and helper suites, verify counts and exact Linux ignores, repeat three real concurrency cases together |
| Assertions | A device list length check could never fail. HTTP test servers ignored partial reads. | Clippy correctness on all targets, real response assertions, complete bounded request headers and backend identifier round trips |
| Coverage | No minimum | Union executable Bun lines from isolated processes and enforce 90% separately on template preferences, webhook logic, transcript-source links and paginated export. Missing reports fail. Other modules and Rust still need review of untested branches. |
| Desktop | Next build and Rust library check separately | Launch a built Linux Tauri binary with production frontend artifacts, a fresh temporary profile, native IPC, real SQLite and a local TLS endpoint. No production webhook or user data. |
| Performance | No index budget | Confirm indexed retrieval stays below a SQLite instruction budget that rejects an intentional full scan. This does not predict device latency. |
| Toolchain | Floating action tags and Linux-only portability tests | Pin third-party actions by commit, verify scanner digests and check the native build flag verifier on Linux, Windows and macOS. Product builds on other platforms remain manual. |
| Security | Locked installs without a PR vulnerability gate | Gitleaks scans introduced commits. GitHub reviewed advisories are checked for added Cargo and pnpm resolutions and exact Python requirements. Outages fail closed. Existing advisories, indirect Python resolutions and private advisories need separate assessment. |
| Merge | No required checks configured at inspection | An always-running job checks all five groups. A separate trusted base workflow inspects PR evidence and changes as data. The ruleset requires both statuses, an up-to-date branch, independent approval and resolved discussions. Repository administration must activate the ruleset. |

## Operating the controls

The trusted workflow uses the target branch to inspect metadata and Git diffs. It has permission to post a commit status and never runs PR code. Keep that boundary intact. For a protected edit, obtain an independent current-head approval and rerun the trusted job. The ruleset also requires a review for ordinary PRs. Text checks catch common skips, trivial assertions and stubs. They cannot prove semantic correctness, detect every bypass or replace review of real outputs. The trusted workflow becomes available only after landing on the default branch.

The [ruleset definition](../.github/quality/main-ruleset.json) is configuration, not evidence of GitHub enforcement. Verify that the named contexts exist on a fresh PR before activation. With repository administration access, inspect existing rules first. Create only if absent. Preserve stronger restrictions. Verify the result on a new PR with a deliberately failing check and no merge attempt.

```bash
gh api repos/Planeshiffhter/meet/rulesets
gh api --method POST repos/Planeshiffhter/meet/rulesets --input .github/quality/main-ruleset.json
gh api repos/Planeshiffhter/meet/rules/branches/main
```

If a check fails, reproduce it with the [mandatory guide](verification.md), correct the defect, and rerun the checks on the new commit. To roll back a regression, revert the specific breaking change in a reviewed PR and retain the regression case. Do not remove required statuses to get a merge through.
