// TESTING.md: a named filter that matches zero tests is a failure. Every filtered run in the
// repo's scripts goes through scripts/sh/require-tests.sh (or, in PowerShell, the same count).
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "../..");

/** Files that run tests: scripts, Justfile, package.json, CI. */
function sources() {
  const out = ["Justfile", "package.json", ".github/workflows/ci.yml"];
  for (const dir of ["scripts/sh", "scripts/win", "scripts/src/commands"]) {
    for (const f of readdirSync(join(ROOT, dir))) if (/\.(sh|ps1|ts)$/.test(f)) out.push(`${dir}/${f}`);
  }
  return out;
}

// A filter: `swift test --filter X`, `cargo test ... --test it <name>::`, or the same split
// over an argv array (`"swift", "test", "--filter"`).
const FILTERED = /swift test --filter|"test", "--filter"|--test it [-\w ]*\w+::/;

describe("filtered test runs", () => {
  // Given every script that runs tests, When a line runs a name filter, Then it is wrapped in
  // require-tests.sh (PowerShell: the line's block checks `running N tests` itself).
  it("go through require-tests", () => {
    const bad = [];
    for (const f of sources()) {
      const text = readFileSync(join(ROOT, f), "utf8");
      text.split("\n").forEach((line, i) => {
        if (!FILTERED.test(line) || /^\s*(#|\/\/|Write-Host)/.test(line) || line.includes("require-tests")) return;
        if (f.endsWith(".ps1") && /running \[1-9\]/.test(text)) return;
        if (f === "scripts/sh/require-tests.sh") return;
        bad.push(`${f}:${i + 1}: ${line.trim()}`);
      });
    }
    assert.deepEqual(bad, []);
  });

  // Given every require-tests.sh run, When a line passes more than one cargo name filter, Then it is flagged:
  // the count is summed over the filters, so a filter that matched none would pass behind the other.
  it("guard one filter per run", () => {
    const bad = [];
    for (const f of sources()) {
      readFileSync(join(ROOT, f), "utf8").split("\n").forEach((line, i) => {
        for (const run of line.split(/&&|;/)) {
          if (!run.includes("require-tests.sh") || !/cargo test/.test(run)) continue;
          if ((run.match(/\s\w+::/g) || []).length > 1) bad.push(`${f}:${i + 1}: ${run.trim()}`);
        }
      });
    }
    assert.deepEqual(bad, []);
  });
});
