const { spawnSync } = require("node:child_process");
const { portability } = require("./expected-tests.json");

function validate(report, required) {
  const cases = [...report.matchAll(/^ok \d+ - (.+)$/gm)].map((m) => m[1].trimEnd());
  const passed = new Set(cases);
  const missing = required.filter((name) => !passed.has(name));
  const counts = ["fail", "cancelled", "skipped", "todo"];
  if (
    !cases.length || cases.length !== passed.size || missing.length ||
    !report.includes(`# pass ${cases.length}\n`) ||
    counts.some((name) => !report.includes(`# ${name} 0\n`))
  ) {
    throw new Error(`Missing, duplicated, skipped or failed portability tests. Missing: ${missing.join(", ")}`);
  }
}

if (require.main === module) {
  const result = spawnSync(
    process.execPath,
    ["--test", "--test-reporter=tap", ".github/verify-portable-ggml.test.cjs"],
    { encoding: "utf8" },
  );
  if (result.error) throw result.error;
  process.stdout.write(result.stdout);
  process.stderr.write(result.stderr);
  if (result.status !== 0) process.exit(1);
  validate(result.stdout.replaceAll("\r\n", "\n"), portability);
}
module.exports = { validate };
