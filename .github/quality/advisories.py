"""Review added locked versions against GitHub's reviewed vulnerability database."""
from collections import defaultdict
from pathlib import Path
import json
import os
import re
import subprocess
import sys
import time
import tomllib
import urllib.parse
import urllib.request

import yaml


def inventory(path, data):
    if Path(path).name == "Cargo.lock":
        packages = tomllib.loads(data)["package"]
        return {("rust", p["name"], p["version"]) for p in packages if "source" in p}
    if path.endswith("yaml"):
        packages = yaml.safe_load(data)["packages"]
        return {("npm", *key.rsplit("@", 1)) for key in packages}
    found = set()
    for line in data.splitlines():
        line = line.split("#")[0].strip()
        if line:
            match = re.fullmatch(r"([\w.-]+)==([\w.+-]+)", line)
            if not match:
                raise ValueError(f"Expected an exact dependency in {path}")
            found.add(("pip", *match.groups()))
    return found


def query(ecosystem, packages):
    params = urllib.parse.urlencode({"ecosystem": ecosystem, "type": "reviewed",
                                     "affects": ",".join(packages), "per_page": 100})
    request = urllib.request.Request("https://api.github.com/advisories?" + params,
                                     headers={"Accept": "application/vnd.github+json"})
    if os.getenv("GH_TOKEN"):
        request.add_header("Authorization", "Bearer " + os.environ["GH_TOKEN"])
    for attempt in range(3):
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                result = json.load(response)
                if not isinstance(result, list):
                    raise ValueError("Missing advisory results")
                return {row["ghsa_id"] for row in result if not row.get("withdrawn_at")}
        except OSError:
            if attempt == 2:
                raise
            time.sleep(2 ** attempt)


def review(added, lookup=query):
    groups = defaultdict(list)
    for ecosystem, name, version in sorted(added):
        groups[ecosystem].append(f"{name}@{version}")
    incidents = []
    for ecosystem, packages in groups.items():
        for start in range(0, len(packages), 10):
            batch = packages[start:start + 10]
            for advisory in sorted(lookup(ecosystem, batch)):
                incidents.append(f"{advisory} in {ecosystem} batch {batch}")
    if incidents:
        raise ValueError("\n".join(incidents))
    print(f"Checked {len(added)} newly resolved package versions against GitHub advisories")


def changes(base):
    """Compare each tracked resolution file with its own prior contents."""
    required = {"Cargo.lock", "frontend/pnpm-lock.yaml", "backend/requirements.txt"}
    tracked = set(subprocess.check_output(["git", "ls-files", "-z"], text=True).split("\0"))
    missing = required - tracked
    if missing:
        raise ValueError(f"Missing mandatory dependency files: {sorted(missing)}")
    previous = set(subprocess.check_output(
        ["git", "ls-tree", "-r", "--name-only", "-z", base], text=True
    ).split("\0"))
    added = set()
    for path in sorted(tracked):
        file = Path(path)
        if file.name not in {"Cargo.lock", "pnpm-lock.yaml", "requirements.txt"}:
            continue
        if file.is_symlink() or not file.is_file():
            raise ValueError(f"Missing or indirect dependency file: {path}")
        before = set()
        if path in previous:
            original = subprocess.check_output(["git", "show", base + ":" + path], text=True)
            before = inventory(path, original)
        added.update(inventory(path, file.read_text()) - before)
    return added


if __name__ == "__main__":
    review(changes(sys.argv[1]))
