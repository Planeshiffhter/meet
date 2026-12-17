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
    r"|(?:eslint-disable|biome-ignore|rustfmt::skip|gitleaks:allow)|#\s*\[allow\(clippy::"
    r"|\bassert!\(\s*true\s*\)|expect\(true\)\.toBe\(true\)"
)
CONTROL = (".github/workflows/", ".github/quality/", ".github/CODEOWNERS",
           ".github/pull_request_template.md", ".github/verify-portable-ggml",
           "docs/verification.md", "AGENTS.md", "CONTRIBUTING.md", "frontend/biome.json",
           "frontend/tsconfig.json", "frontend/bunfig.toml", "frontend/next.config",
           ".cargo/", ".gitleaks", ".gitattributes")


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
    for path, added, removed in changes:
        is_test = bool(TEST.search(path))
        runtime = path.startswith(("frontend/src/", "frontend/src-tauri/", "llama-helper/src/", "backend/app/"))
        if path.startswith(CONTROL):
            protected.add(path)
        if runtime and not is_test:
            implementation = True
        if runtime or is_test:
            if any(DISABLE.search(line) for line in added):
                raise ValueError("New skip, suppression, placeholder or trivial assertion in " + path)
            if is_test or path.endswith(".rs"):
                if any(re.search(r"\b(?:assert\w*|expect)\b", line) for line in added):
                    tests = True
                # Protect edits to existing tests, including multiline expected values.
                if is_test and any(line.strip() for line in removed):
                    protected.add(path)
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
        lines = diff.split("\n")
        yield (path, [s[1:] for s in lines if s.startswith("+") and not s.startswith("+++ ")],
               [s[1:] for s in lines if s.startswith("-") and not s.startswith("--- ")])


def approved(reviews, pr, owner):
    current = {}
    for review in reviews:
        user = review["user"]["login"]
        if review["state"] in ("APPROVED", "CHANGES_REQUESTED", "DISMISSED"):
            current[user] = review
    return any(user != pr["user"]["login"] and
               (user == owner or r["author_association"] in ("MEMBER", "COLLABORATOR")) and
               r["state"] == "APPROVED" and r["commit_id"] == pr["head"]["sha"]
               for user, r in current.items())


def remote():
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    repo = os.environ["GITHUB_REPOSITORY"]
    number = int(event["number"])
    endpoint = f"repos/{repo}/pulls/{number}"
    pr = json.loads(subprocess.check_output(["gh", "api", endpoint]))
    sha = pr["head"]["sha"]
    if sha != event["pull_request"]["head"]["sha"] or pr["base"]["ref"] != "main":
        raise ValueError("Stale event, check the latest revision")
    if pr["draft"]:
        raise ValueError("Draft pull requests cannot pass the merge gate")
    evidence(pr["body"])
    subprocess.run(["git", "fetch", "--no-tags", "origin", f"refs/pull/{number}/head"], check=True)
    if git("rev-parse", "FETCH_HEAD").strip() != sha:
        raise ValueError("Head changed during verification")
    base = git("merge-base", "HEAD", sha).strip()
    sensitive = review_diff(changes(base, sha))
    if sensitive:
        pages = json.loads(subprocess.check_output(["gh", "api", "--paginate", "--slurp",
                                                   endpoint + "/reviews?per_page=100"]))
        if not approved([r for page in pages for r in page], pr, repo.split("/")[0]):
            raise ValueError("Independent approval of this commit required for changes to " +
                             ", ".join(sorted(sensitive)) + ". Rerun after approval.")
    print("Evidence present and verification controls intact")


if __name__ == "__main__":
    remote()
