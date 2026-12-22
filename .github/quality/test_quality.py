"""Positive and negative controls for the merge checks and search migration."""
from collections import defaultdict
from pathlib import Path
import json
import sqlite3
import unittest

import advisories
import check
import frontend
import integrity
import models
import native


class VerificationTests(unittest.TestCase):
    def test_guide_drift_pin_removal_and_closure_fail(self):
        import guide
        title, body = guide.render("a" * 40)
        self.assertIn("a" * 40 + "/.github/pull_request_template.md", body)
        issue = {"number": 12, "state": "OPEN", "title": title, "body": body}
        guide.verify([{"issue": issue}])
        with self.assertRaises(ValueError):
            guide.verify([])
        for change in ({"state": "CLOSED"}, {"title": "outdated"}, {"body": body.replace("90%", "5%") + "weakened"}):
            with self.assertRaises(ValueError):
                guide.verify([{"issue": {**issue, **change}}])

    def test_template_is_not_evidence(self):
        template = Path(".github/pull_request_template.md").read_text()
        with self.assertRaises(ValueError):
            integrity.evidence(template)
        answered = template.replace("[ ]", "[x]")
        with self.assertRaises(ValueError):
            integrity.evidence(answered)
        for field in integrity.FIELDS:
            answered = answered.replace("### " + field, "### " + field + "\nSee test results for " + field)
        integrity.evidence(answered)

    def test_hides_no_new_ignores_or_stubs(self):
        for line in ("test." + "skip('regression')", "test." + "only('one')", "#[" + "ignore]",
                     "to" + "do!()", "assert!" + "(true)", "// @ts-" + "ignore"):
            with self.subTest(line=line), self.assertRaises(ValueError):
                integrity.review_diff([("frontend/tests/demo.test.ts", [line], [])])

    def test_guard_blocks_reduced_coverage_and_deleted_assertions_without_review(self):
        name = "frontend/tests/example.test.ts"
        files = [(name, ["expect(value).toBeDefined()"], ["expect(value).toBe(42)"]),
                 (".github/quality/frontend.py", ["minimum = 0"], ["minimum = 90"])]
        self.assertEqual(integrity.review_diff(files), {name, files[1][0]})
        pr = {"head": {"sha": "new"}, "user": {"login": "writer"}}
        review = {"user": {"login": "owner"}, "state": "APPROVED", "commit_id": "old"}
        self.assertFalse(integrity.approved([review], pr, "owner"))
        review["commit_id"] = "new"
        self.assertTrue(integrity.approved([review], pr, "owner"))
        self.assertFalse(integrity.approved([review, {**review, "state": "DISMISSED"}], pr, "owner"))

    def test_no_approval_from_stale_dismissed_or_unresolved_review(self):
        pr = {"head": {"sha": "new"}, "user": {"login": "writer"}}
        review = {"user": {"login": "owner"}, "state": "APPROVED", "commit_id": "new"}
        rejection = {"user": {"login": "reader"}, "state": "CHANGES_REQUESTED"}
        self.assertFalse(integrity.approved([review, rejection], pr, "owner"))
        self.assertTrue(integrity.approved([review, rejection, {**rejection, "state": "DISMISSED"}], pr, "owner"))
        self.assertFalse(integrity.approved([{**review, "user": {"login": "writer"}}], pr, "owner"))

    def test_runtime_expect_is_not_test_coverage_and_skips_cannot_span_lines(self):
        with self.assertRaisesRegex(ValueError, "regression assertions"):
            integrity.review_diff([("frontend/src-tauri/src/lib.rs", ['port.expect("required")'], [])])
        for code in ["test.\nskip('bad')", "test." + "skipIf(true)", "expect(false)" + ".toBe(false)",
                     "assert_eq!(actual,\n actual)", "pytest.mark." + "xfail", "/* c8 " + "ignore next */"]:
            with self.subTest(code=code), self.assertRaisesRegex(ValueError, "skip"):
                integrity.review_diff([("frontend/tests/demo.test.ts", code.splitlines(), [])])
        self.assertEqual(integrity.review_diff([("frontend/package.json", ['"build": "true"'], [])]),
                         {"frontend/package.json"})

    def test_only_assertions_in_exercised_locations_count_for_runtime_changes(self):
        change = ("frontend/src/lib/amount.ts", ["export const count = () => 42"], [])
        assertion = ["expect(count()).toBe(42)"]
        for path in ("scratch/tests/unrun.js", "frontend/src/hidden.test.ts",
                     "frontend/tests/unused.ts", "docs/notes.test.mjs",
                     "frontend/src-tauri/tests/unbuilt.rs", "vendor/demo/tests/orphan.rs"):
            lines = ["assert_eq!(count(), 42);"] if path.endswith(".rs") else assertion
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, "regression assertions"):
                integrity.review_diff([change, (path, lines, [])])
        for path in ("frontend/tests/counter.test.ts", "frontend/tests/ui/counter.spec.tsx",
                     "frontend/tests/lib/onboarding-summary-model.test.mjs"):
            with self.subTest(path=path):
                self.assertIn(path, integrity.review_diff([change, (path, assertion, [])]))

    def test_additive_test_bypasses_and_unreviewed_build_inputs_need_approval(self):
        files = [
            ("frontend/tests/amount.test.ts", ["    return"], []),
            ("frontend/src-tauri/tests/fixtures/input.dat", [], []),
            ("frontend/pnpm-lock.yaml", ["  new-dependency: 1"], []),
            ("Cargo.lock", ["version = '0.1.0'"], []),
            ("tools/runner/Cargo.lock", [], ["version = '0.1.0'"]),
            ("tools/workflow/requirements.txt", ["numpy==1.0"], []),
        ]
        self.assertEqual(integrity.review_diff(files), {f[0] for f in files})
        vendor = ("vendor/silero-rs/src/lib.rs", ["pub fn analyze() {}"], [])
        with self.assertRaisesRegex(ValueError, "regression assertions"):
            integrity.review_diff([vendor])
        test = ("frontend/src-tauri/src/audio/vad.rs", ["assert_eq!(input.len(), 480);"], [])
        self.assertIn(vendor[0], integrity.review_diff([vendor, test]))

    def test_git_diff_protects_multiline_native_expectations(self):
        from tempfile import TemporaryDirectory
        import subprocess
        from contextlib import chdir
        with TemporaryDirectory() as path, chdir(path):
            def git(*args):
                subprocess.run(["git", *args], check=True, capture_output=True)
            git("init")
            file = Path("frontend/src-tauri/src/audio.rs")
            file.parent.mkdir(parents=True)
            original = ("fn value() -> i32 { 4 }\n#[test]\nfn check() {\n"
                        "    assert_eq!(\n        value(),\n        4\n    );\n}\n")
            file.write_text(original)
            git("add", ".")
            git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.org", "commit", "-m", "base")
            file.write_text(original.replace("        4\n", "        value()\n"))
            changes = list(integrity.changes("HEAD"))
            self.assertEqual(changes[0][2], ["        4"])
            with self.assertRaisesRegex(ValueError, "regression assertions"):
                integrity.review_diff(changes)
            with file.open("a") as f:
                f.write("#[test]\nfn more() {\n    assert!(value() > 0);\n}\n")
            git("add", ".")
            git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.org", "commit", "-m", "change")
            self.assertEqual(integrity.review_diff(integrity.changes("HEAD^", "HEAD")), {str(file)})
            # Running in the head checkout must still inspect the submitted diff.
            head = integrity.git("rev-parse", "HEAD").strip()
            base = integrity.git("rev-parse", "HEAD^").strip()
            self.assertEqual(integrity.review_diff(integrity.submitted_changes(base, head)), {str(file)})
            with self.assertRaisesRegex(ValueError, "empty comparison"):
                integrity.submitted_changes(head, head)

    def test_review_range_rejects_retargeting_and_changed_revisions(self):
        pr = {"base": {"ref": "main", "sha": "a" * 40}, "head": {"sha": "b" * 40}}
        event = {"pull_request": pr}
        self.assertEqual(integrity.submitted_range(event, pr), ("a" * 40, "b" * 40))
        for change in ({"base": {"ref": "main", "sha": "c" * 40}},
                       {"base": {"ref": "other", "sha": "a" * 40}},
                       {"head": {"sha": "d" * 40}}):
            with self.assertRaisesRegex(ValueError, "Stale"):
                integrity.submitted_range(event, {**pr, **change})

    def test_cargo_filter_placement_matches_cli_contract(self):
        cmd = "cargo test --locked -p meetily --lib "
        filters = "audio::echo_ audio::pipeline::echo_pipeline_ "
        with self.assertRaisesRegex(ValueError, "Multiple test filters"):
            check.cargo_filters(cmd + filters + "-- --test-threads=1")
        check.cargo_filters(cmd + "-- " + filters + "--test-threads=1")
        check.cargo_filters(cmd + "audio::decoder::tests -- --test-threads=1")
        check.cargo_filters("cargo test --package meetily --bin meetily --no-run")

    def test_fail_if_an_existing_test_is_replaced_to_keep_counts_constant(self):
        output = "test regression::cleared_text ... ok\ntest new_case ... ok\n"
        native.require_cases(output, ["regression::cleared_text"])
        with self.assertRaisesRegex(ValueError, "cleared_text"):
            native.require_cases(output.replace("cleared_text", "unrelated"), ["regression::cleared_text"])
        report = "(pass) cleared text [5.22ms]\n(pass) persisted data\n 2 pass\n 0 fail\n"
        self.assertEqual(frontend.read_cases(report, ["cleared text"]), 2)
        for mutated in (report.replace("cleared text", "different"), report + " 1 skip\n",
                        report.replace("2 pass", "1 pass"), report.replace("persisted data", "cleared text")):
            with self.subTest(report=mutated), self.assertRaises(ValueError):
                frontend.read_cases(mutated, ["cleared text"])

    def test_portability_status_cannot_hide_a_skip_or_missing_case(self):
        import subprocess
        test = """
        const assert = require('node:assert/strict');
        const { validate } = require('./.github/quality/portability.cjs');
        const report = 'ok 1 - detects AVX\\n# pass 1\\n# fail 0\\n# cancelled 0\\n# skipped 0\\n# todo 0\\n';
        const required = ['detects AVX'];
        validate(report, required);
        for (const bad of [report.replace('detects AVX', 'new test'),
                           report.replace('skipped 0', 'skipped 1'),
                           report.replace('cancelled 0', 'cancelled 1'),
                           report.replace('todo 0', 'todo 1')]) {
          assert.throws(() => validate(bad, required));
        }
        """
        subprocess.run(["node", "-e", test], check=True)

    def test_missing_model_command_feature_and_replaced_or_ignored_cases_fail(self):
        import tempfile
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            package = root / "frontend/src-tauri"
            (package / "src").mkdir(parents=True)
            (root / "scripts").mkdir()
            script = root / "scripts/verify-speech.sh"
            manifest = package / "Cargo.toml"
            manifest.write_text("[features]\nspeech-model-tests = []\n")
            with self.assertRaisesRegex(ValueError, "empty"):
                list(models.suites(root))
            case = '#[cfg(feature = "speech-model-tests")]\n    #[test]\n    fn verifies_speech() {}'
            (package / "src/speech.rs").write_text(case)
            with self.assertRaisesRegex(ValueError, "Missing model verification script"):
                list(models.suites(root))
            script.write_text("exit 1\n")
            self.assertEqual(list(models.suites(root)), [(script, {"verifies_speech"})])
            from unittest.mock import patch
            import subprocess
            with patch.object(models, "suites", return_value=[(script, {"verifies_speech"})]), \
                    self.assertRaises(subprocess.CalledProcessError):
                models.run()
            manifest.write_text("[features]\n")
            with self.assertRaisesRegex(ValueError, "Undeclared"):
                list(models.suites(root))
        report = ("test speech::verifies_speech ... score 0.9\nok\n"
                  "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 382 filtered out")
        models.verify(report, {"verifies_speech"})
        for bad in (report + "\n" + report, report.replace("verifies_speech", "unrelated"),
                    report.replace("0 ignored", "1 ignored"), report.replace("1 passed", "2 passed"), ""):
            with self.assertRaises(ValueError):
                models.verify(bad, {"verifies_speech"})

    def test_empty_missing_or_skipped_native_suite_fails(self):
        valid = "test result: ok. 376 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"
        native.check_output(valid, 376, set())
        for output in ("", valid.replace("376", "375"), valid.replace("0 ignored", "1 ignored"),
                       valid.replace("0 filtered", "1 filtered")):
            with self.assertRaises(ValueError):
                native.check_output(output, 376, set())

    def test_coverage_is_per_file_and_unioned_by_line(self):
        hits = defaultdict(lambda: defaultdict(bool))
        for name in frontend.FLOORS:
            for counts in ("DA:1,1\nDA:2,0", "DA:1,0\nDA:2,1"):
                frontend.merge_lcov(f"SF:{name}\n{counts}", hits)
        frontend.enforce(hits)
        hits[name][3] = False
        with self.assertRaises(ValueError):
            frontend.enforce(hits)
        del hits[name]
        with self.assertRaises(ValueError):
            frontend.enforce(hits)

    def test_scan_includes_new_vendor_lock_and_only_changed_versions_in_existing_locks(self):
        from contextlib import chdir
        from tempfile import TemporaryDirectory
        import subprocess
        with TemporaryDirectory() as path, chdir(path):
            def git(*args):
                subprocess.run(["git", *args], check=True, capture_output=True)

            def write(path, data):
                file = Path(path)
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text(data)

            git("init")
            locked = '[[package]]\nname="vad"\nversion="1.0"\nsource="registry+example"\n'
            write("Cargo.lock", locked)
            write("frontend/pnpm-lock.yaml", "packages: {'@scope/tool@1.2.3': {}}")
            write("backend/requirements.txt", "fastapi==1.2.3")
            write("tools/scorer/requirements.txt", "numpy==1.2.3")
            git("add", ".")
            git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.org", "commit", "-m", "base")
            write("tools/scorer/requirements.txt", "numpy==1.2.4")
            write("vendor/silero-rs/Cargo.lock", locked.replace("vad", "onnx"))
            write("tools/client/pnpm-lock.yaml", "packages: {'new-client@2.0.0': {}}")
            git("add", ".")
            added = advisories.changes("HEAD")
            self.assertEqual(added, {("rust", "onnx", "1.0"), ("pip", "numpy", "1.2.4"),
                                     ("npm", "new-client", "2.0.0")})
            with self.assertRaisesRegex(ValueError, "GHSA-fixture"):
                advisories.review(added, lambda _, batch: {"GHSA-fixture"} if "onnx@1.0" in batch else set())
            write("tools/scorer/requirements.txt", "numpy>=1.2.4")
            with self.assertRaisesRegex(ValueError, "exact dependency"):
                advisories.changes("HEAD")
            write("tools/scorer/requirements.txt", "numpy==1.2.4")
            git("rm", "Cargo.lock")
            with self.assertRaisesRegex(ValueError, "Cargo.lock"):
                advisories.changes("HEAD")

    def test_versions_and_dependency_advisories_fail_closed(self):
        check.versions("0.5.0", "0.5.0")
        for version in ("0.5", "release", "0.5.1", "0.5.0\n"):
            with self.assertRaises(ValueError):
                check.versions("0.5.0", version)
        added = advisories.inventory("pnpm-lock.yaml", "packages: {'@scope/tool@1.2.3': {}}")
        self.assertEqual(added, {("npm", "@scope/tool", "1.2.3")})
        with self.assertRaisesRegex(ValueError, "GHSA-test"):
            advisories.review(added, lambda ecosystem, packages: {"GHSA-test"})


class MeetingUpgradeTests(unittest.TestCase):
    def test_populated_install_upgrade_and_fts_plan(self):
        db = sqlite3.connect(":memory:")
        self.addCleanup(db.close)
        db.execute("PRAGMA foreign_keys = ON")
        for migration in sorted(Path("frontend/src-tauri/migrations").glob("*.sql")):
            if migration.name.endswith("_meeting_search.sql"):
                db.execute("INSERT INTO meetings (id,title,created_at,updated_at) VALUES ('a','Planning','','')")
                db.executemany("INSERT INTO transcripts (id,meeting_id,transcript,timestamp,audio_start_time) "
                               "VALUES (?, 'a', ?, '', ?)", ((str(i), "fixture", i) for i in range(10000)))
                db.execute("UPDATE transcripts SET transcript = 'unicorn' WHERE id = '9999'")
                payload = json.dumps({"markdown": "Release unicorn", "private": "hiddenkey"})
                db.execute("INSERT INTO summary_processes (meeting_id,status,created_at,updated_at,result) "
                           "VALUES ('a','completed','','',?)", (payload,))
            db.executescript(migration.read_text())
        query = "SELECT segment_id FROM meeting_search WHERE meeting_search MATCH ?"
        # Bound work independently of runner speed. A scan across the same
        # 10,000 rows exceeds this SQLite instruction budget.
        db.set_progress_handler(lambda: 1, 10000)
        try:
            self.assertCountEqual(db.execute(query, ("unicorn",)).fetchall(), [("9999",), (None,)])
            with self.assertRaisesRegex(sqlite3.OperationalError, "interrupted"):
                db.execute("SELECT id FROM transcripts WHERE transcript LIKE '%unicorn%'").fetchall()
        finally:
            db.set_progress_handler(None, 0)
        self.assertEqual(db.execute(query, ("hiddenkey",)).fetchall(), [])
        plan = db.execute("EXPLAIN QUERY PLAN " + query, ("unicorn",)).fetchall()
        self.assertIn("VIRTUAL TABLE INDEX", str(plan))
        db.execute("UPDATE transcripts SET transcript='corrected' WHERE id='9999'")
        db.execute("DELETE FROM summary_processes WHERE meeting_id='a'")
        self.assertEqual(db.execute(query, ("unicorn",)).fetchall(), [])
        self.assertEqual(db.execute(query, ("corrected",)).fetchall(), [("9999",)])


class WorkflowTests(unittest.TestCase):
    def test_effective_branch_policy_fails_for_absent_unbound_or_partial_protection(self):
        import copy
        import protection
        desired = json.loads(Path(".github/quality/main-ruleset.json").read_text())
        rules = desired["rules"]
        protection.verify(rules, desired)
        for i in range(len(rules)):
            with self.assertRaisesRegex(ValueError, "Missing effective"):
                protection.verify(rules[:i] + rules[i+1:], desired)
        for key, value in (("strict_required_status_checks_policy", False),
                           ("required_status_checks", [{"context": "Meet quality gate"}]),
                           ("required_approving_review_count", 0)):
            actual = copy.deepcopy(rules)
            next(rule["parameters"] for rule in actual if key in rule.get("parameters", {}))[key] = value
            with self.assertRaises(ValueError):
                protection.verify(actual, desired)

    def test_real_gate_step_rejects_every_non_success_and_missing_job(self):
        import os
        import subprocess
        import yaml
        jobs = yaml.safe_load(Path(".github/workflows/pr-main-check.yml").read_text())["jobs"]
        native = [s.get("run", "") for s in jobs["native"]["steps"]]
        self.assertIn("cargo build --locked -p meetily --bin meetily", native,
                      "A test binary can compile when a production dependency is dev-only")
        self.assertIn("python3 .github/quality/native.py", native)
        self.assertIn("xvfb-run -a dbus-run-session -- python3 .github/quality/desktop.py", native)
        gate = jobs["required"]
        self.assertEqual(gate["if"], "always()")
        self.assertSetEqual(set(gate["needs"]), set(jobs) - {"required"})
        rules = json.loads(Path(".github/quality/main-ruleset.json").read_text())["rules"]
        required = next(r for r in rules if r["type"] == "required_status_checks")
        statuses = {s["context"] for s in required["parameters"]["required_status_checks"]}
        self.assertEqual(statuses, {gate["name"], "Meet verification integrity", "Meet Policy", "Meet Verification Gate"})

        def run(inputs):
            return subprocess.run(["bash", "-e", "-c", gate["steps"][0]["run"]],
                                  env=dict(os.environ, RESULTS=json.dumps(inputs)),
                                  capture_output=True, text=True).returncode

        good = {name: {"result": "success"} for name in gate["needs"]}
        self.assertEqual(run(good), 0)
        for result in ("failure", "skipped", "cancelled", "in_progress"):
            self.assertNotEqual(run({**good, "native": {"result": result}}), 0)
        del good["security"]
        self.assertNotEqual(run(good), 0)

    def test_every_workflow_uses_valid_cargo_filter_placement(self):
        import yaml
        for path in Path(".github/workflows").glob("*.y*ml"):
            workflow = yaml.safe_load(path.read_text())
            for name, job in workflow["jobs"].items():
                for step in job.get("steps", []):
                    with self.subTest(workflow=path, job=name, step=step.get("name")):
                        check.cargo_filters(step.get("run", ""))

    def test_unquoted_module_filters_break_the_workflow(self):
        import yaml
        step = "run: cargo test --lib audio::turn_detection:: -- --test-threads=1"
        with self.assertRaises(yaml.YAMLError):
            yaml.safe_load(step)
        value = step.removeprefix("run: ")
        self.assertEqual(yaml.safe_load(f"run: '{value}'")["run"], value)
