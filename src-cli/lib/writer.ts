/**
 * The one owner of every change the CLI makes to the host project: files, folders, modes,
 * deletions and tools that write (xcodegen). With `--dry-run` each call prints what it
 * would do (a line diff for patched text files) and touches nothing.
 */
import { execFileSync, type ExecFileSyncOptions } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, relative } from "node:path";

let dryRun = false;
let planned = 0;

export function setDryRun(on: boolean | undefined): void {
  dryRun = Boolean(on);
  if (dryRun) {
    console.log("Dry run: nothing is written. Planned changes:");
    process.once("exit", (code) => {
      if (code === 0) console.log(`\nDry run: ${planned} change(s) planned, nothing written.`);
    });
  }
}

/** citty arg shared by every command that writes. */
export const dryRunArg = {
  "dry-run": {
    type: "boolean",
    description: "Print every file it would create, overwrite or patch; write nothing",
    default: false,
  },
} as const;

const show = (p: string) => relative(process.cwd(), p) || p;

function plan(action: string, path: string, extra?: string): void {
  planned++;
  console.log(`  [dry-run] ${action} ${show(path)}${extra ? `\n${extra}` : ""}`);
}

export interface WriteOptions {
  /** Edit-in-place of a file the user owns (project.yml, tauri.conf.json): print a diff. */
  patch?: boolean;
  mode?: number;
}

/** Write text or bytes; parents are created. Unchanged content is not rewritten. */
export function writeFile(path: string, content: string | Buffer, opts: WriteOptions = {}): void {
  const data = typeof content === "string" ? Buffer.from(content, "utf-8") : content;
  const before = existsSync(path) ? readFileSync(path) : null;
  if (before?.equals(data) && opts.mode === undefined) return;
  if (dryRun) {
    if (before?.equals(data)) return;
    if (!before) plan("create", path);
    else if (opts.patch) plan("patch", path, lineDiff(before.toString("utf-8"), data.toString("utf-8")));
    else plan("overwrite", path);
    return;
  }
  mkdirSync(dirname(path), { recursive: true });
  if (!before?.equals(data)) writeFileSync(path, data);
  if (opts.mode !== undefined) chmodSync(path, opts.mode);
}

export function copyFile(src: string, dest: string, opts: WriteOptions = {}): void {
  writeFile(dest, readFileSync(src), opts);
}

export function mkdirp(dir: string): void {
  if (existsSync(dir)) return;
  if (dryRun) return; // implied by the files planned inside it
  mkdirSync(dir, { recursive: true });
}

export function remove(path: string): void {
  if (!existsSync(path)) return;
  if (dryRun) return plan("delete", path);
  rmSync(path, { recursive: true, force: true });
}

/** Run a tool that writes into the project (xcodegen). */
export function runTool(cmd: string, args: string[], opts: ExecFileSyncOptions): void {
  if (dryRun) return plan("run", opts.cwd ? String(opts.cwd) : ".", `      ${cmd} ${args.join(" ")}`);
  execFileSync(cmd, args, opts);
}

/**
 * Unified-style hunks (one context line, `@@ line N` = line in the new file) of a minimal
 * line diff (LCS). Project files are small (≲ a few hundred lines): the quadratic table is fine.
 */
export function lineDiff(a: string, b: string, context = 1): string {
  const x = a.split("\n");
  const y = b.split("\n");
  const n = x.length;
  const m = y.length;
  const lcs: number[][] = Array.from({ length: n + 1 }, () => new Array<number>(m + 1).fill(0));
  for (let i = n - 1; i >= 0; i--)
    for (let j = m - 1; j >= 0; j--)
      lcs[i][j] = x[i] === y[j] ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
  const ops: { t: " " | "-" | "+"; text: string; line: number }[] = [];
  let i = 0;
  let j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && x[i] === y[j]) ops.push({ t: " ", text: x[i++], line: ++j });
    else if (i < n && (j === m || lcs[i + 1][j] >= lcs[i][j + 1])) ops.push({ t: "-", text: x[i++], line: j + 1 });
    else ops.push({ t: "+", text: y[j++], line: j });
  }
  const near = (k: number) => ops.slice(Math.max(0, k - context), k + context + 1).some((o) => o.t !== " ");
  const out: string[] = [];
  let open = false;
  ops.forEach((o, k) => {
    if (!near(k)) return void (open = false);
    if (!open) out.push(`      @@ line ${o.line}`);
    open = true;
    out.push(`      ${o.t} ${o.text}`);
  });
  return out.join("\n");
}
