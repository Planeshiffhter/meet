"""Render the standing guide and compare the pinned GitHub copy with the repository."""
import argparse
import json
from pathlib import Path
import posixpath
import re
import subprocess

ROOT = "https://github.com/Planeshiffhter/meet"
GUIDE = Path("docs/verification.md")


def render(sha):
    if not re.fullmatch("[a-f0-9]{40}", sha):
        raise ValueError("Supply the full, immutable revision of the guide")
    title, body = GUIDE.read_text().split("\n", 1)
    base = f"{ROOT}/blob/{sha}/"

    def link(match):
        ref = match.group(1)
        if "://" in ref or ref.startswith("#"):
            return match[0]
        return "](" + base + posixpath.normpath("docs/" + ref) + ")"

    body = re.sub(r"\]\(([^)]+)\)", link, body).strip()
    return title.removeprefix("# "), (body + f"\n\n[Repository guide]({base}docs/verification.md)"
                                    f" · [Review findings and before/after audit]({base}docs/quality-audit.md)\n")


def verify(issues):
    issue = next((item["issue"] for item in issues if item["issue"]["number"] == 12), None)
    if not issue or issue["state"] != "OPEN":
        raise ValueError("The mandatory guide must remain open and pinned as issue #12")
    body = issue["body"].replace("\r\n", "\n").strip()
    revision = re.search(re.escape(ROOT) + r"/blob/([a-f0-9]{40})/docs/verification\.md", body)
    if not revision:
        raise ValueError("Missing immutable guide reference")
    title, expected = render(revision[1])
    if issue["title"] != title or expected.strip() != body:
        raise ValueError("Pinned guide differs from docs/verification.md. Render and update issue #12.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--render", metavar="COMMIT")
    args = parser.parse_args()
    if args.render:
        print(render(args.render)[1], end="")
    else:
        query = ('{repository(owner:"Planeshiffhter",name:"meet"){'
                 'pinnedIssues(first:3){nodes{issue{number state title body}}}}}')
        result = json.loads(subprocess.check_output(["gh", "api", "graphql", "-f", "query=" + query]))
        verify(result["data"]["repository"]["pinnedIssues"]["nodes"])
        print("Issue #12 is open, pinned and consistent with the mandatory guide")
