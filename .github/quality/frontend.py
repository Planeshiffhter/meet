"""Run every Bun file in isolation and merge executable-line hits, never percentages."""
from collections import defaultdict
from pathlib import Path
import re
import subprocess
import tempfile

FLOORS = {
    "src/lib/template-preference.ts": 90,
    "src/lib/summary-webhook.ts": 90,
    "src/lib/transcript-source.ts": 90,
    "src/lib/transcript-export.ts": 90,
}


def merge_lcov(report, hits):
    source = None
    for row in report.splitlines():
        if row.startswith("SF:"):
            source = row[3:].removeprefix("./").replace("\\", "/")
        elif row.startswith("DA:") and source:
            line, count, *_ = row[3:].split(",")
            hits[source][int(line)] |= int(count) > 0


def enforce(hits):
    for name, minimum in FLOORS.items():
        lines = hits.get(name, {})
        covered = sum(lines.values())
        print(f"{name}: {covered}/{len(lines)} lines, minimum {minimum}%")
        if not lines or covered * 100 < minimum * len(lines):
            raise ValueError(f"Insufficient coverage for {name}")


def run():
    tests = sorted(p for p in Path("frontend/tests").rglob("*") if p.is_file()
                   and re.search(r"\.(test|spec)\.[cm]?[jt]sx?$", p.name))
    if Path("frontend/tests/lib/onboarding-summary-model.test.mjs") not in tests:
        raise ValueError("Missing standalone onboarding checks")
    hits = defaultdict(lambda: defaultdict(bool))
    total = 0
    for path in tests:
        filename = "./" + path.relative_to("frontend").as_posix()
        if filename == "./tests/lib/onboarding-summary-model.test.mjs":
            subprocess.run(["node", filename], cwd="frontend", check=True)
            continue
        with tempfile.TemporaryDirectory() as directory:
            result = subprocess.run(["bun", "test", filename, "--coverage",
                                     "--coverage-reporter=lcov", "--coverage-dir", directory],
                                    cwd="frontend", text=True, stdout=subprocess.PIPE,
                                    stderr=subprocess.STDOUT)
            print(result.stdout, flush=True)
            result.check_returncode()
            passed = re.search(r"^\s*([1-9]\d*) pass$", result.stdout, re.M)
            if not passed or re.search(r"^\s*[1-9]\d* (skip|todo|fail)", result.stdout, re.M):
                raise ValueError(f"Empty, skipped or failed suite: {path}")
            total += int(passed[1])
            merge_lcov((Path(directory) / "lcov.info").read_text(), hits)
    print(f"{total} Bun tests across {len(tests)} frontend files including standalone checks")
    if total < 96:
        raise ValueError("Missing frontend tests")
    enforce(hits)


if __name__ == "__main__":
    run()
