"""Require every model test build and verify its named Rust cases independently."""
from pathlib import Path
import re
import subprocess
import tomllib

FEATURE = re.compile(r"([a-z][a-z0-9-]*)-model-tests")
CASE = re.compile(
    r'^\s*#\[cfg\(feature\s*=\s*"([^"]+-model-tests)"\)\]\s*'
    r'#\[test\]\s*fn\s+(\w+)\s*\(', re.M
)


def suites(root=Path(".")):
    package = root / "frontend/src-tauri"
    features = tomllib.loads((package / "Cargo.toml").read_text()).get("features", {})
    cases = {name: set() for name in features if name.endswith("-model-tests")}
    for path in (package / "src").rglob("*.rs"):
        for name, case in CASE.findall(path.read_text()):
            if name not in cases or case in cases[name]:
                raise ValueError(f"Undeclared or duplicate model case {name}::{case}")
            cases[name].add(case)
    for name, required in sorted(cases.items()):
        match = FEATURE.fullmatch(name)
        if not match or not required:
            raise ValueError(f"Invalid or empty model feature {name}")
        script = root / "scripts" / f"verify-{match[1]}.sh"
        if not script.is_file() or script.is_symlink():
            raise ValueError(f"Missing model verification script {script}")
        yield script, required


def verify(output, required):
    # libtest starts a line before the test body writes --nocapture diagnostics.
    # Require one complete result with a success for every observed name.
    cases = re.findall(r"^test (\S+) \.\.\. ", output, re.M)
    summaries = re.findall(r"^test result: .*", output, re.M)
    if len(summaries) != 1 or not cases or len(cases) != len(set(cases)) or not re.match(
        rf"test result: ok\. {len(cases)} passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out",
        summaries[0],
    ):
        raise ValueError("Missing, ambiguous or incomplete model test report")
    missing = required - {case.split("::")[-1] for case in cases}
    if missing:
        raise ValueError(f"Missing model tests: {sorted(missing)}")


def run():
    # Execute only in the read-only PR test job. Never in pull_request_target.
    for script, required in suites():
        print(f"Running {script} for {sorted(required)}", flush=True)
        result = subprocess.run(["bash", str(script)], stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, text=True, timeout=1200)
        print(result.stdout, flush=True)
        result.check_returncode()
        verify(result.stdout, required)
