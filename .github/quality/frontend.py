"""Run every Bun file in isolation and merge executable-line hits, never percentages."""
from collections import defaultdict
from pathlib import Path
import json
import os
import re
import subprocess
import tempfile

from integrity import FRONTEND_SUITE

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


def read_cases(output, required):
    summary = re.findall(r"^\s*([1-9]\d*) pass$", output, re.M)
    passed = {re.sub(r" \[[0-9.]+ms\]$", "", name)
              for name in re.findall(r"^\(pass\) (.+)$", output, re.M)}
    if (len(summary) != 1 or len(passed) != int(summary[0]) or
            re.search(r"^\s*[1-9]\d* (skip|todo|fail)", output, re.M)):
        raise ValueError("Empty, ambiguous, skipped or failed Bun suite")
    missing = set(required) - passed
    if missing:
        raise ValueError(f"Missing frontend cases: {sorted(missing)}")
    return len(passed)


def run():
    inventory = json.loads(Path(__file__).with_name("expected-tests.json").read_text())["bun"]
    tests = sorted(p for p in Path("frontend/tests").rglob("*") if p.is_file()
                   and FRONTEND_SUITE.fullmatch(p.as_posix()))
    if Path("frontend/tests/lib/onboarding-summary-model.test.mjs") not in tests:
        raise ValueError("Missing standalone onboarding checks")
    missing = set(inventory) - {p.relative_to("frontend").as_posix() for p in tests}
    if missing:
        raise ValueError(f"Missing frontend suites: {sorted(missing)}")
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
                                    cwd="frontend", text=True, env=dict(os.environ, NO_COLOR="1"), stdout=subprocess.PIPE,
                                    stderr=subprocess.STDOUT)
            print(result.stdout, flush=True)
            result.check_returncode()
            total += read_cases(result.stdout, inventory.get(filename[2:], []))
            merge_lcov((Path(directory) / "lcov.info").read_text(), hits)
    print(f"{total} Bun tests across {len(tests)} frontend files including standalone checks")
    if total < 96:
        raise ValueError("Missing frontend tests")
    enforce(hits)


if __name__ == "__main__":
    run()
