"""Fast preflight. Stage new files before checking the diff."""
from pathlib import Path
import difflib
import json
import re
import subprocess
import shlex
import sys
import tomllib

from integrity import changes, review_diff


def versions(*values):
    if len(set(values)) != 1 or not re.fullmatch(r"(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)", values[0]):
        raise ValueError(f"Expected consistent major.minor.patch versions, got {values}")


def rust_format(base, name):
    # The legacy tree predates rustfmt. Enforce every new line without forcing
    # unrelated rewrites of old modules in a bug fix.
    original = subprocess.run(["git", "show", f"{base}:{name}"], capture_output=True, text=True)
    source = Path(name).read_text()
    formatted = subprocess.check_output(
        ["rustfmt", "--edition", "2021", "--config", "skip_children=true", "--emit", "stdout"],
        input=source, text=True)
    lines = source.splitlines()
    updated = set()
    for op, _, _, start, end in difflib.SequenceMatcher(None, original.stdout.splitlines(), lines,
                                                         autojunk=False).get_opcodes():
        if op != "equal":
            updated.update(range(start, end))
    if not source.endswith("\n") and source:
        raise ValueError("Missing newline in " + name)
    for op, start, end, _, _ in difflib.SequenceMatcher(None, lines, formatted.splitlines(),
                                                         autojunk=False).get_opcodes():
        if op != "equal" and updated.intersection(range(start, max(start + 1, end))):
            raise ValueError(f"Run rustfmt --edition 2021 on {name} near line {start + 1}")


def cargo_filters(text):
    """Cargo accepts one positional test filter. libtest accepts several."""
    for line in text.replace("\\\n", " ").splitlines():
        command = re.search(r"\bcargo\s+test\s+(.+)$", line)
        if not command or line.lstrip().startswith("#"):
            continue
        args = iter(shlex.split(command[1], comments=True))
        count = 0
        for arg in args:
            if arg in ("--", "|", "&&", "||", ";"):
                break
            if arg in ("-p", "--package", "--manifest-path", "--bin", "--test", "--profile",
                       "--features", "-F", "--target", "--target-dir", "--jobs", "-j", "--color",
                       "--message-format", "--config", "--exclude", "--example", "--bench"):
                next(args, None)
            elif not arg.startswith("-"):
                count += 1
        if count > 1:
            raise ValueError("Multiple test filters must follow cargo test --")


def main(base):
    versions(*(json.loads(Path(p).read_text())["version"] for p in
               ("frontend/package.json", "frontend/src-tauri/tauri.conf.json")),
             tomllib.loads(Path("frontend/src-tauri/Cargo.toml").read_text())["package"]["version"])
    subprocess.run(["git", "diff", "--check", base], check=True)
    for workflow in Path(".github/workflows").glob("*.y*ml"):
        text = workflow.read_text()
        for action in re.findall(r"^\s*(?:-\s*)?uses:\s*([^\s]+)", text, re.M):
            if not action.startswith("./") and not re.fullmatch(r"[\w./-]+@[0-9a-f]{40}", action):
                raise ValueError(f"{workflow}: unpinned {action}")
    summaries = []
    for file in ["AGENTS.md", "CONTRIBUTING.md"]:
        if "docs/verification.md" not in Path(file).read_text():
            raise ValueError(f"Missing mandatory guide link in {file}")
        summaries.append(Path(file).read_text().split("## Mandatory feature implementation and testing\n",1)[-1].split("\n## ",1)[0].strip())
    if summaries[0] != summaries[1] or "issues/12" not in summaries[0]:
        raise ValueError("Keep the mandatory sections in AGENTS.md and CONTRIBUTING.md identical")
    for ref in re.findall(r"\]\(([^)#]+)", Path("docs/verification.md").read_text()):
        if "://" not in ref and not (Path("docs") / ref).is_file():
            raise ValueError(f"Broken guide reference: {ref}")
    changed = list(changes(base))
    print("Independent review paths:", sorted(review_diff(changed)))
    js = []
    for name, *_ in changed:
        path = Path(name)
        if not path.is_file():
            continue
        if path.suffix == ".rs" and name.startswith(("frontend/src-tauri/", "llama-helper/")):
            rust_format(base, name)
        if name.startswith(("frontend/src/", "frontend/tests/")) and path.suffix in (".ts", ".tsx", ".js", ".mjs", ".jsx"):
            js.append(path.relative_to("frontend").as_posix())
    if js:
        subprocess.run(["pnpm", "exec", "biome", "ci", "--error-on-warnings", *js],
                       cwd="frontend", check=True)
    print("Versions, guide links, pins, changed source formatting and lint passed")


if __name__ == "__main__":
    main(sys.argv[1])
