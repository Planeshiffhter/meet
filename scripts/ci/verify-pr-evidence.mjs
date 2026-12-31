#!/usr/bin/env node
/**
 * Fail-closed PR Evidence, Security & Test Report Validator for Planeshiffhter/meet.
 * Exit code 0 = PASSED, Exit code 1 = FAILED.
 */
import fs from 'node:fs';
import path from 'node:path';

const MASTER_TRACKERS = ['3', '6', '7', '12', '18', '92'];

const FORBIDDEN_DIFF_PATTERNS = [
  { name: 'skipped_test', regex: /\b(?:it|test|describe)\.(?:skip|only)\s*\(|#\[ignore\]/ },
  { name: 'continue_on_error', regex: /continue-on-error\s*:\s*true/i },
  { name: 'todo_or_fixme', regex: /\b(?:TODO|FIXME)\b/ },
  {
    name: 'spoofable_identity_header',
    regex: /['"`](?:x-actor-roles|x-actor-permissions|x-tenant-id|x-actor-id)['"`]/i,
  },
  {
    name: 'non_crypto_placeholder_hash',
    regex: /(?:2166136261|16777619|14695981039346656037|\bfnv1a\b|\bmd5_hash\b)/i,
  },
];

export function validatePrBody(body) {
  const errors = [];
  if (!body || typeof body !== 'string' || body.trim().length < 20) {
    errors.push('PR body is missing or too short.');
    return errors;
  }

  const requiredSections = ['Summary', 'Verification', 'Negative Cases', 'Rollback Plan'];
  for (const sec of requiredSections) {
    const re = new RegExp(`^#{1,3}\\s+${sec}\\b`, 'im');
    if (!re.test(body)) {
      errors.push(`PR body missing required section heading: ## ${sec}`);
    }
  }

  for (const tracker of MASTER_TRACKERS) {
    const closingRe = new RegExp(`\\b(?:closes|fixes|resolves)\\s+#${tracker}\\b`, 'i');
    if (closingRe.test(body)) {
      errors.push(
        `PR body must NOT use Closes/Fixes/Resolves on master tracker #${tracker}; use "Part of #${tracker}".`
      );
    }
  }

  return errors;
}

export function validateDiffText(diffText) {
  const errors = [];
  if (!diffText || typeof diffText !== 'string') {
    return errors;
  }

  let currentFile = '';
  const lines = diffText.split(/\r?\n/);
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (line.startsWith('+++ b/')) {
      currentFile = line.slice(6).trim();
      continue;
    }
    if (!line.startsWith('+') || line.startsWith('+++')) {
      continue;
    }
    // Skip validator itself and its unit test fixture definitions
    if (
      currentFile === 'scripts/ci/verify-pr-evidence.mjs' ||
      currentFile === 'scripts/ci/verify-pr-evidence.test.mjs' ||
      currentFile.startsWith('docs/engineering/') ||
      currentFile.startsWith('ci/') ||
      currentFile === 'AGENTS.md' ||
      currentFile === 'CONTRIBUTING.md'
    ) {
      continue;
    }
    const added = line.slice(1);
    for (const rule of FORBIDDEN_DIFF_PATTERNS) {
      // The trusted scanner declares the same literals as the policy it enforces.
      if (currentFile === '.github/quality/integrity.py' &&
          rule.name === 'todo_or_fixme' && added.trim() === String.raw`r"|\b(?:todo!|unimplemented!)\s*\(|\b(?:TODO|FIXME)\b|@ts-(?:ignore|nocheck)"`) continue;
      if (rule.regex.test(added)) {
        errors.push(`Forbidden pattern [${rule.name}] in ${currentFile || 'diff'}: ${added.trim().slice(0, 120)}`);
      }
    }
  }
  return errors;
}

export function validateTestReport(report) {
  const errors = [];
  if (!report || typeof report !== 'object') {
    errors.push('Test report JSON is missing or invalid.');
    return errors;
  }
  const passed = Number(report.passed ?? 0);
  const failed = Number(report.failed ?? -1);
  const skipped = Number(report.skipped ?? -1);

  if (!Number.isSafeInteger(report.passed) || passed <= 0) {
    errors.push(`Test report must record passed > 0 (got ${report.passed}).`);
  }
  if (report.failed !== 0) {
    errors.push(`Test report must record failed === 0 (got ${report.failed}).`);
  }
  if (report.skipped !== 0) {
    errors.push(`Test report must record skipped === 0 (got ${report.skipped}).`);
  }
  if (!Array.isArray(report.suites) || report.suites.length === 0) {
    errors.push('Test report must contain a non-empty suites array.');
  } else {
    const names = new Set();
    let count = 0;
    for (const suite of report.suites) {
      if (!suite || typeof suite.name !== 'string' || !suite.name.trim() || names.has(suite.name) ||
          !Number.isSafeInteger(suite.passed) || suite.passed < 1 || suite.failed !== 0 || suite.skipped !== 0) {
        errors.push('Missing, duplicate, empty or unsuccessful suite.');
        continue;
      }
      names.add(suite.name);
      count += suite.passed;
    }
    if (count !== report.passed) errors.push('Suite counts do not match the reported total.');
  }
  return errors;
}

export function runValidation({ prBody, diffText, testReport }) {
  const errors = [
    ...validatePrBody(prBody),
    ...validateDiffText(diffText),
    ...validateTestReport(testReport),
  ];
  return {
    status: errors.length === 0 ? 'PASSED' : 'FAILED',
    errors,
  };
}

function parseArgs(argv) {
  const args = {};
  for (let i = 2; i < argv.length; i++) {
    const key = argv[i];
    if (key.startsWith('--') && i + 1 < argv.length) {
      args[key.slice(2)] = argv[++i];
    }
  }
  return args;
}

const isCli =
  process.argv[1] && path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname);

if (isCli) {
  const args = parseArgs(process.argv);
  const prBody = args['pr-body'] ? fs.readFileSync(args['pr-body'], 'utf8') : '';
  const diffText = args['diff'] ? fs.readFileSync(args['diff'], 'utf8') : '';
  let testReport = null;
  if (args['test-report']) {
    try {
      testReport = JSON.parse(fs.readFileSync(args['test-report'], 'utf8'));
    } catch (e) {
      console.error(`FAILED: unable to parse --test-report JSON: ${e.message}`);
      process.exit(1);
    }
  }
  const result = runValidation({ prBody, diffText, testReport });
  console.log(JSON.stringify(result, null, 2));
  process.exit(result.status === 'PASSED' ? 0 : 1);
}
