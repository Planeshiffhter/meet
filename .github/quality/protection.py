"""Inspect effective main rules, including application bindings, without changing GitHub."""
import json
from pathlib import Path
import re
import subprocess
import sys


def verify(rules, desired):
    if not isinstance(rules, list):
        raise ValueError("GitHub did not return effective rules")
    by_type = {}
    for rule in rules:
        by_type.setdefault(rule["type"], []).append(rule.get("parameters", {}))
    for requirement in desired["rules"]:
        key = requirement["type"]
        actual = by_type.get(key, [])
        if not actual:
            raise ValueError("Missing effective rule " + key)
        expected = requirement.get("parameters", {})
        if key == "pull_request":
            for name, value in expected.items():
                if value and not any(item.get(name, 0) >= value for item in actual):
                    raise ValueError(f"Insufficient pull request rule {name}")
        if key == "required_status_checks":
            for check in expected["required_status_checks"]:
                if not any(item.get("strict_required_status_checks_policy") and
                           any(all(target.get(k) == v for k, v in check.items())
                               for target in item.get("required_status_checks", [])) for item in actual):
                    raise ValueError("Missing strict, app-bound check " + check["context"])


def main(repo):
    if not re.fullmatch(r"[\w.-]+/[\w.-]+", repo):
        raise ValueError("Use owner/repository")
    definition = json.loads(Path(__file__).with_name("main-ruleset.json").read_text())
    actual = subprocess.check_output(["gh", "api", f"repos/{repo}/rules/branches/main"])
    verify(json.loads(actual), definition)
    print("GitHub reports the required main rules. Also inspect bypass actors and exercise a failing PR.")


if __name__ == "__main__":
    main(sys.argv[1])
