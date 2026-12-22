import test from 'node:test';
import assert from 'node:assert/strict';
import { runValidation, validateDiffText, validatePrBody, validateTestReport } from './verify-pr-evidence.mjs';

const VALID_BODY = `
## Summary
Part of #6 (R10-F01..R10-F05)

## Verification
- cargo fmt --check passed
- cargo clippy --locked --all-targets -- -D warnings passed
- cargo test --locked --all-targets passed

## Negative Cases
- Missing auth header returns 401 with Cache-Control: no-store
- Cross-tenant request returns 403

## Rollback Plan
Revert the feature commit and disable the route flag.
`;

const VALID_REPORT = {
  passed: 12,
  failed: 0,
  skipped: 0,
  suites: [{ name: 'meet-auth-guard', passed: 12, failed: 0, skipped: 0 }],
};

test('passes when PR body, diff, and test report satisfy all rules', () => {
  const res = runValidation({
    prBody: VALID_BODY,
    diffText: '+++ b/core/meet-auth-guard/src/lib.rs\n+pub fn ok() -> bool { true }\n',
    testReport: VALID_REPORT,
  });
  assert.equal(res.status, 'PASSED');
  assert.equal(res.errors.length, 0);
});

test('fails when PR body uses Closes on master tracker #6 or #7', () => {
  const errors = validatePrBody(`${VALID_BODY}\nCloses #6\nFixes #7\n`);
  assert.ok(errors.some((e) => e.includes('#6')));
  assert.ok(errors.some((e) => e.includes('#7')));
});

test('protects rollout and SaaS trackers without blocking ordinary references', () => {
  const errors = validatePrBody(`${VALID_BODY}\nResolves #18\ncloses #92\n`);
  assert.equal(errors.length, 2);
  assert.ok(errors.some((e) => e.includes('#18')));
  assert.ok(errors.some((e) => e.includes('#92')));
  assert.deepEqual(validatePrBody(`${VALID_BODY}\nPart of #18 and #92\n`), []);
});

test('fails when PR body is missing required sections', () => {
  const errors = validatePrBody('## Summary\nJust a short note.');
  assert.ok(errors.length >= 3);
});

test('fails when diff introduces spoofable identity headers, skipped tests, or FNV-1a', () => {
  const badDiff = [
    '+++ b/core/example/src/routes.rs',
    '+let tid = headers.get("x-tenant-id");',
    '+#[' + 'ignore]',
    '+let hash = 2166136261u32;',
    '+// TO' + 'DO: wire real db',
  ].join('\n');
  const errors = validateDiffText(badDiff);
  assert.equal(errors.length, 4);
});

test('fails when test report has failed > 0, skipped > 0, or passed === 0', () => {
  assert.ok(validateTestReport({ passed: 0, failed: 0, skipped: 0, suites: [] }).length >= 2);
  assert.ok(validateTestReport({ passed: 5, failed: 1, skipped: 0, suites: [{ name: 'a', passed: 5, failed: 0, skipped: 0 }] }).length === 1);
  assert.ok(validateTestReport({ passed: 5, failed: 0, skipped: 2, suites: [{ name: 'a', passed: 5, failed: 0, skipped: 0 }] }).length === 1);
});

test('rejects mismatched totals, duplicate suites, empty suites and skipped cases', () => {
  const suite = VALID_REPORT.suites[0];
  for (const suites of [[{ ...suite, passed: 1 }], [suite, suite], [null], [{ ...suite, skipped: 1 }], [{...suite, passed: 0}]]) {
    assert.ok(validateTestReport({ ...VALID_REPORT, suites }).length > 0);
  }
});

test('the trusted scanner definition cannot exempt other additions in its file', () => {
  const diff = '+++ b/.github/quality/integrity.py\n+// TO' + 'DO: unfinished';
  assert.equal(validateDiffText(diff).length, 1);
});
