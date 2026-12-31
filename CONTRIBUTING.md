# Contributing to Meet

Thank you for contributing to Meet! Current application work belongs in `frontend/` and its Rust/Tauri core; `backend/` is an unsupported legacy archive.

## Mandatory feature implementation and testing

Every contributor and AI agent must follow the [Mandatory Feature Implementation, Testing & Verification Guide](docs/verification.md) and [pinned issue #12](https://github.com/Planeshiffhter/meet/issues/12). Map every requirement to the real entry point, implementation, evidence and observed outcome. Reproduce defects before fixing them. Include unit, integration, end-to-end, negative and regression tests, review security and resource bounds, and run the applicable platform, migration, concurrency, dependency and model checks. Follow the guide's exact local commands and complete the [PR checklist](.github/pull_request_template.md).

Keep incomplete or unverified work in draft. Never lower coverage, hide errors, remove protection or replace assertions to get a passing build. Preserve named regressions in the [test inventory](.github/quality/expected-tests.json) and run the exact CI commands. Record blocked checks and review the actual acceptance path even when CI is green. Changes to the policy or existing tests require independent review of the current commit. Keep this section, the guide, the issue and the checklist consistent. See [the audit](docs/quality-audit.md) for concrete failures and limits.

## Before You Start

> [!IMPORTANT]
> Before starting contribution work, and again before proposing publication, search [open and closed issues](https://github.com/Planeshiffhter/meet/issues?q=is%3Aissue) and [open and closed PRs](https://github.com/Planeshiffhter/meet/pulls?q=is%3Apr). Search the underlying problem, related components, and alternative wording, not just the proposed title.
>
> Use an existing issue when it covers the problem; an issue without an implementation is still an opportunity to contribute. If a PR already implements the same change, coordinate with its author before starting a competing contribution. Discuss a materially different approach before proceeding separately.

- Discuss substantial features, architectural changes, and large refactors in an issue before implementation. Straightforward bug fixes and documentation corrections can go directly to a focused PR without creating an issue just for the PR.
- Read any issue or PR supplied for the work, including its discussion and linked contributions.
- Keep each PR focused on one problem. Similar symptoms may have different causes: compare reproduction steps, affected versions, and platforms before treating reports as duplicates. Report related links and explain what overlaps or differs.
- If GitHub access is unavailable, state that the duplicate search was not completed. Do not claim that no related work exists. Local work can continue with this limitation made explicit.
- Local-only edits and investigations do not require a GitHub search. Do not turn an investigation into speculative issues or overlapping PRs.
- If you use a coding agent, have it read [AGENTS.md](AGENTS.md). A new agent session is not a reason to open another issue.

## AI Assistance

> [!IMPORTANT]
> AI-assisted code and writing are welcome. You are responsible for reviewing, understanding, and verifying everything you submit, including factual claims and test results. Never include private prompts, meeting content, or credentials in submissions.
>
> Agents need explicit user authorization for each action: committing, pushing, opening issues or PRs, or posting comments. Permission to edit locally is not permission to publish. Before authorizing publication, review the related issue/PR links, a concise explanation of the change, verification results, and known limitations.

## Development Workflow

### Branch Strategy

- `main` - Production branch
- Feature branches should be created from `main`

### Getting Started

1. Fork the repository
2. Clone your fork:

   ```bash
   git clone https://github.com/YOUR_USERNAME/meet.git
   cd meet
   ```

3. Add the original repository as upstream:

   ```bash
   git remote add upstream https://github.com/Planeshiffhter/meet.git
   ```

4. Create a new branch from `main`:

   ```bash
   git checkout main
   git pull upstream main
   git checkout -b feature/your-feature-name
   ```

### Development Process

1. Start from the latest `main` branch
2. Create a new branch for each feature/fix
3. Make your changes
4. Add executable assertions for every changed behavior and failure path
5. Run relevant checks and record any platform or hardware limitations
6. Update documentation if necessary

### Issue Creation

Use the [issue forms](https://github.com/Planeshiffhter/meet/issues/new/choose) for bug reports, feature requests, and documentation issues. Search existing issues and PRs first. If a report already exists, add useful reproduction details there rather than opening another report.

For bugs, provide the app version, OS and architecture, installation method, reproduction steps, and expected versus actual behavior. Include relevant settings, redacted logs, or screenshots where useful. Build-tool versions are only needed when relevant to a source-build problem.

> [!WARNING]
> Do not publish private recordings, transcripts, credentials, or unredacted logs. Use synthetic examples or redact sensitive information before attaching files.

### Pull Request Process

1. Open a focused PR from your feature branch to `main`.
2. Link related issues or discussions when applicable. Link overlapping PRs and explain any distinct approach; do not create duplicate work silently.
3. Complete the [PR template](.github/pull_request_template.md), including your duplicate search and verification results.
4. Review your own changes, run relevant local checks, and report their results.
5. Request maintainer review and address feedback.
6. Keep the PR up to date with `main`. A maintainer merges it after approval.

### Submission Templates

The [PR template](.github/pull_request_template.md) and [issue forms](.github/ISSUE_TEMPLATE/) are the maintained submission formats. Templates provide prompts; maintainers still assess scope, evidence, and possible duplicates.

## Code Style

- Read the relevant source and follow existing patterns and code style
- Avoid unrelated cleanup and unnecessary dependencies
- Use meaningful variable and function names
- Add comments for complex logic
- Keep functions small and focused
- Write clear commit messages

## Commit Message Format

```
<type>(<scope>): <subject>

<body>

<footer>
```

Types:

- feat: New feature
- fix: Bug fix
- docs: Documentation changes
- style: Code style changes
- refactor: Code refactoring
- test: Adding/updating tests
- chore: Maintenance tasks

## Testing

- Add regression coverage for every reproducible defect. Record a failing control and the fixed result.
- Run checks relevant to the affected code and exercise the changed path.
- State the commands, platform, and observed results in the PR, along with checks you could not run. Do not claim a build, test, or hardware check passed without running it.
- For documentation-only changes, verify links, instructions and configuration. CI still runs the full gate.

## Documentation

- Update documentation for new features
- Keep README up to date
- Document API changes
- Add comments for complex code

## Review Process

1. PRs require at least one review
2. Address all review comments
3. Keep the PR up to date with `main`
4. Squash commits if requested

## Getting Help

- Ask usage and setup questions in [GitHub Discussions](https://github.com/Planeshiffhter/meet/discussions).
- Use the [development resources](#development-resources) below for development questions.
- Use issues for actionable bug reports, feature requests, and documentation problems.

## Development Resources

- [Build instructions](docs/BUILDING.md)
- [Linux build instructions](docs/building_in_linux.md)
- [GPU acceleration guide](docs/GPU_ACCELERATION.md)
- [Architecture overview](docs/architecture.md)
- [PR template](.github/pull_request_template.md)
- [Issue forms](.github/ISSUE_TEMPLATE/)


## License

By contributing, you agree that your contributions will be licensed under the project's MIT License.

## Shared operations contracts

Keep #3, #6, #7, #12 and #18 open. Reference the relevant tracker and feature ID with “Part of”. Check current work before changing public contracts. See [verification](docs/engineering/verification.md) and [controls](docs/engineering/controls.md). Preserve tenant-scoped SQLite WAL storage, verified identities, role checks, versioned REST and authenticated events, and a working console. A contract alone does not complete a feature. Keep feature crates isolated and run formatting, strict Clippy, and every target with the locked manifest. Include negative cases and a recovery procedure in the PR.
