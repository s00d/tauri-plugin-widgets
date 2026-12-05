import { defineCommand } from "citty";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { repoRoot } from "../utils/workspace.js";

// TESTING.md inventory vs the Rust tests (tests/it, push/tests/it, src/ unit tests):
//  - every test a row names exists as an `fn` in that module;
//  - every module of tests/it and push/tests/it has a row.
// A row's test names are its backticked snake_case words outside parentheses (those describe what a test checks).

type Table = { heading: string; dir: string; files: (root: string, module: string) => string[] };

function rsFiles(path: string): string[] {
  if (!existsSync(path)) return [];
  if (!statSync(path).isDirectory()) return path.endsWith(".rs") ? [path] : [];
  return readdirSync(path).flatMap((n) => rsFiles(join(path, n)));
}

/** tests/it/<m>.rs plus its submodule dir tests/it/<m>/. */
const itModule = (dir: string) => (root: string, m: string) => [
  ...rsFiles(join(root, dir, `${m}.rs`)),
  ...rsFiles(join(root, dir, m)),
];

/** `desktop::island` → src/desktop/island.rs (or the nearest parent file: `rasterize::helper_tests` → src/rasterize.rs). */
function srcModule(root: string, m: string): string[] {
  const parts = m.split("::");
  for (let n = parts.length; n > 0; n--) {
    const p = join(root, "src", ...parts.slice(0, n));
    for (const f of [`${p}.rs`, join(p, "mod.rs")]) if (existsSync(f)) return [f];
  }
  return [];
}

const TABLES: Table[] = [
  { heading: "### Rust `tests/it`", dir: "tests/it", files: itModule("tests/it") },
  { heading: "### Rust `src/`", dir: "", files: srcModule },
  { heading: "### Push crate `push/tests/it`", dir: "push/tests/it", files: itModule("push/tests/it") },
];

/** Drop parenthesized text, nested parens included. */
function outsideParens(s: string): string {
  let out = "";
  let depth = 0;
  for (const c of s) {
    if (c === "(") depth++;
    else if (c === ")") depth = Math.max(0, depth - 1);
    else if (depth === 0) out += c;
  }
  return out;
}

function rows(text: string, heading: string): { module: string; tests: string[] }[] {
  const start = text.indexOf(`\n${heading}`);
  if (start < 0) throw new Error(`TESTING.md: no "${heading}" section`);
  const body = text.slice(start + heading.length + 1).split(/\n#{2,3} /)[0];
  const out: { module: string; tests: string[] }[] = [];
  for (const line of body.split("\n")) {
    const cells = line.split(/(?<!\\)\|/).slice(1, -1).map((c) => c.trim());
    const module = /^`([\w:]+)`/.exec(cells[0] ?? "")?.[1];
    if (!module) continue;
    const testCell = outsideParens(cells[cells.length - 1]);
    const tests = [...testCell.matchAll(/`([a-z][a-z0-9_]*(?:::[a-z0-9_]+)*)`/g)].map((m) => m[1]);
    out.push({ module, tests });
  }
  return out;
}

function modulesOf(root: string, dir: string): string[] {
  const main = readFileSync(join(root, dir, "main.rs"), "utf8");
  return [...main.matchAll(/^\s*(?:pub\s+)?mod\s+(\w+)\s*;/gm)].map((m) => m[1]).filter((m) => m !== "common");
}

export function checkTestingInventory(root: string): string[] {
  const text = readFileSync(join(root, "TESTING.md"), "utf8");
  const errors: string[] = [];
  for (const t of TABLES) {
    const listed = rows(text, t.heading);
    for (const { module, tests } of listed) {
      const files = t.files(root, module);
      if (!files.length) {
        errors.push(`${t.heading}: row \`${module}\`: no such module`);
        continue;
      }
      const src = files.map((f) => readFileSync(f, "utf8")).join("\n");
      for (const test of tests) {
        const name = test.split("::").pop()!;
        if (!new RegExp(`\\bfn\\s+${name}\\s*[(<]`).test(src)) {
          errors.push(`${t.heading}: row \`${module}\`: no test \`${test}\``);
        }
      }
    }
    if (t.dir) {
      const rowsByName = new Set(listed.map((r) => r.module));
      for (const m of modulesOf(root, t.dir)) {
        if (!rowsByName.has(m)) errors.push(`${t.heading}: module \`${m}\` (${t.dir}) has no row`);
      }
    }
  }
  return errors;
}

export const testingInventoryCommand = defineCommand({
  meta: {
    name: "testing-inventory",
    description: "Check TESTING.md's Rust inventory against tests/it, push/tests/it and src/ tests",
  },
  run() {
    const errors = checkTestingInventory(repoRoot());
    for (const e of errors) console.error(e);
    console.log(errors.length ? `TESTING.md inventory: ${errors.length} problem(s)` : "TESTING.md inventory: OK");
    if (errors.length) process.exit(1);
  },
});
