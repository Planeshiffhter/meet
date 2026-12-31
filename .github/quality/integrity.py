"""Run from the trusted base. Read Git objects as data. Never check out the PR."""
from pathlib import Path
import json
import os
import re
import subprocess

CHECKS = (
    "I mapped every acceptance criterion to evidence.",
    "I ran the listed tests and reviewed their assertions.",
    "I documented unverified scope, risks and rollback.",
    "I checked related work and followed the mandatory guide.",
)
FIELDS = ("Scope and acceptance", "Environment", "Commands", "Observed results",
          "Regression evidence", "Remaining gaps", "Risk and rollback")
TEST = re.compile(r"(?:\.(?:test|spec)\.[cm]?[jt]sx?$|/tests/|/test_[^/]+\.py$)")
ASSERT = re.compile(r"\b(?:assert\w*!?|expect|test|it|describe|panic!|should_panic|tokio::test)\b")
DISABLE = re.compile(
    r"#\s*\[\s*(?:ignore|cfg_attr\(.*ignore)|\b(?:it|describe|test|suite)\s*\.\s*(?:only|skip|todo|fixme)\b"
    r"|\b(?:xit|xtest|xdescribe|fit|fdescribe)\s*\(|@(?:unittest\.)?(?:skip|expectedFailure)"
    r"|\b(?:todo!|unimplemented!)\s*\(|\b(?:TODO|FIXME)\b|@ts-(?:ignore|nocheck)"
    r"|\b(?:test|it|describe)\s*\.\s*(?:skipIf|runIf|fails|failing)\b|\bpytest\.(?:mark\.)?(?:skip|xfail)"
    r"|\b(?:c8|istanbul|v8)\s+ignore\b|#\[\s*cfg\s*\(\s*(?:any\(\)|not\(test\))\s*\)\s*\]\s*#\[test\]"
    r"|(?:eslint-disable|biome-ignore|rustfmt::skip|gitleaks:allow)|#\s*\[allow\(clippy::"
    r"|\bassert!\s*\(\s*true\s*[,)]|\bexpect\s*\(\s*(true|false|null)\s*\)\s*\.to(?:Be|Equal)\(\s*\1\s*\)"
    r"|\bassert_eq!\s*\(\s*(\w+)\s*,\s*\2\s*[,)]"
)
NATIVE_SOURCES = ("frontend/src-tauri/src/", "llama-helper/src/")
FRONTEND_SUITE = re.compile(r"frontend/tests/(?:.*/)?[^/]+\.(?:test|spec)\.[cm]?[jt]sx?")
CONTROL = ("vendor/", "Cargo.lock", "frontend/pnpm-lock.yaml", "frontend/src-tauri/.cargo/",
           ".github/workflows/", ".github/quality/", ".github/CODEOWNERS",
           ".github/pull_request_template.md", ".github/verify-portable-ggml",
           "docs/verification.md", "AGENTS.md", "CONTRIBUTING.md", "frontend/biome.json",
           "frontend/tsconfig.json", "frontend/bunfig.toml", "frontend/next.config",
           ".cargo/", ".gitleaks", ".gitattributes", ".github/actions/", ".github/scripts/",
           "scripts/verify-", "frontend/.npmrc", "frontend/package.json", "frontend/src-tauri/build.rs",
           "frontend/src-tauri/Cargo.toml", "Cargo.toml", "llama-helper/Cargo.toml",
           "backend/requirements.txt", "frontend/pnpm-workspace.yaml", "frontend/.cargo/")
RUST_TEST = re.compile(r"#\s*\[\s*(?:(?:tokio::)?test\b|cfg\s*\(\s*test\s*\))")
RUST_CHECK = re.compile(r"^\s*(?:[\w:]+::)?(?:debug_)?assert(?:_eq|_ne|_matches)?!\s*\(")
SCRIPT_CHECK = re.compile(r"^\s*(?:await\s+)?(?:expect\s*\(|assert(?:\.\w+)?\s*\(|assert\s+|self\.assert\w+\()")


def evidence(body):
    body = re.sub(r"<!--.*?-->", "", body or "", flags=re.S)
    for label in FIELDS:
        item = re.search(r"^### " + re.escape(label) + r"\s*\n(.*?)(?=^##|\Z)", body, re.M | re.S)
        if not item or len(item[1].strip()) < 12 or re.match(r"(?i)^(todo|tbd|pending|n/a\b)", item[1].strip()):
            raise ValueError("Missing PR evidence under " + label)
    for item in CHECKS:
        if not re.search(r"^- \[[xX]\] " + re.escape(item) + r"\s*$", body, re.M):
            raise ValueError("Incomplete PR checklist: " + item)


def review_diff(changes):
    implementation = tests = False
    protected = set()
    for path, added, removed, *metadata in changes:
        # Deleting only an expected value from a multiline Rust assertion
        # leaves its macro untouched. Use the base file to protect such edits.
        old_test, new_assertions = metadata[0] if metadata else (False, added)
        is_test = bool(TEST.search(path))
        runtime = path.startswith(("frontend/src/", "frontend/src-tauri/", "llama-helper/src/", "backend/app/"))
        # Even an insertion can invalidate a test, for example an early
        # return before an existing assertion or an altered binary fixture.
        dependency = Path(path).name in {"Cargo.lock", "pnpm-lock.yaml", "requirements.txt", "Cargo.toml", "package.json"}
        if path.startswith(CONTROL) or dependency or is_test or old_test:
            protected.add(path)
        if path.startswith("vendor/") and path.endswith(".rs"):
            runtime = True
        if runtime and not is_test:
            implementation = True
        if runtime or is_test:
            if DISABLE.search("\n".join(added)):
                raise ValueError("New skip, suppression, placeholder or trivial assertion in " + path)
            # Keep this aligned with frontend.run and the native Cargo targets.
            # A test-looking path alone says nothing about whether CI runs it.
            if FRONTEND_SUITE.fullmatch(path):
                tests |= any(SCRIPT_CHECK.search(line) for line in new_assertions)
            if path.startswith(NATIVE_SOURCES) and path.endswith(".rs"):
                tests |= any(RUST_CHECK.search(line) for line in new_assertions)
            if path.endswith(".rs") and any(ASSERT.search(line) for line in removed):
                protected.add(path)
    if implementation and not tests:
        raise ValueError("Runtime changes need executable regression assertions")
    return protected


def git(*args):
    return subprocess.check_output(["git", *args]).decode("utf-8", errors="strict")


def changes(base, head=None):
    refs = [base] if head is None else [base, head]
    paths = git("diff", "--no-renames", "--name-only", "-z", *refs).split("\0")
    for path in filter(None, paths):
        if any(ord(c) < 32 for c in path):
            raise ValueError("Control characters in path")
        diff = git("--literal-pathspecs", "diff", "--no-ext-diff", "--no-textconv",
                   "--no-renames", "-U0", *refs, "--", path)
        # Parse only diff hunks, avoiding ambiguity with +++/--- in content.
        added, removed, positions = [], [], []
        lineno = None
        for line in diff.split("\n"):
            hunk = re.match(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@", line)
            if hunk:
                lineno = int(hunk[1])
            elif lineno is not None:
                if line.startswith("-"):
                    removed.append(line[1:])
                elif line.startswith("+"):
                    added.append(line[1:])
                    positions.append(lineno)
                    lineno += 1
                elif line.startswith(" "):
                    lineno += 1
        old_test, assertions = False, added
        if path.endswith(".rs") and path.startswith(NATIVE_SOURCES):
            if removed:
                old_test = bool(RUST_TEST.search(git("show", f"{base}:{path}")))
            if added:
                source = Path(path).read_text() if head is None else git("show", f"{head}:{path}")
                first = RUST_TEST.search(source)
                old_test = old_test or bool(first)
                start = source.count("\n", 0, first.start()) + 1 if first else None
                assertions = [line for row, line in zip(positions, added) if start and row > start]
        yield path, added, removed, (old_test, assertions)


def approved(reviews, pr, owner):
    current = {}
    for review in reviews:
        user = review["user"]["login"]
        if review["state"] in ("APPROVED", "CHANGES_REQUESTED", "DISMISSED"):
            current[user] = review
    if any(r["state"] == "CHANGES_REQUESTED" for r in current.values()):
        return False
    return any(user != pr["user"]["login"] and
               (user == owner or r["author_association"] in ("MEMBER", "COLLABORATOR")) and
               r["state"] == "APPROVED" and r["commit_id"] == pr["head"]["sha"]
               for user, r in current.items())


def submitted_range(event, pr):
    # Local replays may run in a checkout of the PR. HEAD would compare
    # that commit to itself, silently missing every protected edit.
    base, head = pr["base"]["sha"], pr["head"]["sha"]
    requested = event["pull_request"]
    if (pr["base"]["ref"] != "main" or requested["base"]["sha"] != base
            or requested["head"]["sha"] != head):
        raise ValueError("Stale event, check the latest revision")
    if any(not re.fullmatch("[a-f0-9]{40}", ref) for ref in (base, head)):
        raise ValueError("Invalid GitHub revision")
    return base, head


def submitted_changes(base, head):
    common = git("merge-base", base, head).strip()
    proposed = list(changes(common, head))
    if not proposed:
        raise ValueError("Cannot verify an empty comparison")
    return proposed


def remote():
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    repo = os.environ["GITHUB_REPOSITORY"]
    number = int(event["number"])
    endpoint = f"repos/{repo}/pulls/{number}"
    pr = json.loads(subprocess.check_output(["gh", "api", endpoint]))
    base, sha = submitted_range(event, pr)
    if pr["draft"]:
        raise ValueError("Draft pull requests cannot pass the merge gate")
    evidence(pr["body"])
    subprocess.run(["git", "fetch", "--no-tags", "origin", f"refs/pull/{number}/head"], check=True)
    if git("rev-parse", "FETCH_HEAD").strip() != sha:
        raise ValueError("Head changed during verification")
    sensitive = review_diff(submitted_changes(base, sha))
    if sensitive:
        pages = json.loads(subprocess.check_output(["gh", "api", "--paginate", "--slurp",
                                                   endpoint + "/reviews?per_page=100"]))
        if not approved([r for page in pages for r in page], pr, repo.split("/")[0]):
            raise ValueError("Independent approval of this commit required for changes to " +
                             ", ".join(sorted(sensitive)) + ". Rerun after approval.")
    print("Evidence present and verification controls intact")


if __name__ == "__main__":
    remote()
