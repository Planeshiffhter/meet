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
import native


class VerificationTests(unittest.TestCase):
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
    def test_real_gate_step_rejects_every_non_success_and_missing_job(self):
        import os
        import subprocess
        import yaml
        jobs = yaml.safe_load(Path(".github/workflows/pr-main-check.yml").read_text())["jobs"]
        gate = jobs["required"]
        self.assertEqual(gate["if"], "always()")
        self.assertSetEqual(set(gate["needs"]), set(jobs) - {"required"})
        rules = json.loads(Path(".github/quality/main-ruleset.json").read_text())["rules"]
        required = next(r for r in rules if r["type"] == "required_status_checks")
        statuses = {s["context"] for s in required["parameters"]["required_status_checks"]}
        self.assertEqual(statuses, {gate["name"], "Meet verification integrity"})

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

    def test_unquoted_module_filters_break_the_workflow(self):
        import yaml
        step = "run: cargo test --lib audio::turn_detection:: -- --test-threads=1"
        with self.assertRaises(yaml.YAMLError):
            yaml.safe_load(step)
        value = step.removeprefix("run: ")
        self.assertEqual(yaml.safe_load(f"run: '{value}'")["run"], value)
