import { defineCommand } from "citty";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { repoRoot } from "../utils/workspace.js";

// Checks the hand-written docs (docs/content, README.md, skills/):
//  - every ```ts / ```tsx fence type-checks against guest-js (the package's own sources);
//  - every internal link (`/route#anchor`, the site URL, a relative file) points at a page and heading that exist.
// A fence that is deliberately partial opts out with `<!-- docs-lint: skip -->` on the line above it.

const SITE = "https://s00d.github.io/tauri-plugin-widgets";
const SKIP = "<!-- docs-lint: skip -->";
// Pages docs/scripts/generate.mjs writes at site build time (gitignored) and the app's own pages.
const EXTRA_ROUTES = ["/", "/constructor", "/api/reference", "/api/commands", "/api/permissions", "/changelog"];

type Doc = { file: string; text: string };
type Fence = { file: string; line: number; lang: string; code: string };

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? walk(p) : p.endsWith(".md") ? [p] : [];
  });
}

function loadDocs(root: string): Doc[] {
  const files = [...walk(join(root, "docs/content")), join(root, "README.md"), ...walk(join(root, "skills"))];
  return files
    .map((file) => ({ file, text: readFileSync(file, "utf8") }))
    .filter((d) => !/^---\n[\s\S]*?\ngenerated: true\n/.test(d.text));
}

function fences(doc: Doc): Fence[] {
  const out: Fence[] = [];
  const lines = doc.text.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const open = /^(\s*)(`{3,})(\S*)/.exec(lines[i]);
    if (!open) continue;
    const [, indent, ticks, lang] = open;
    let j = i + 1;
    while (j < lines.length && !lines[j].trimStart().startsWith(ticks)) j++;
    const skip = lines[i - 1]?.trim() === SKIP;
    if (!skip && ["ts", "typescript", "tsx"].includes(lang)) {
      const code = lines.slice(i + 1, j).map((l) => (l.startsWith(indent) ? l.slice(indent.length) : l)).join("\n");
      out.push({ file: doc.file, line: i + 1, lang, code });
    }
    i = j;
  }
  return out;
}

/** Heading anchor as @nuxtjs/mdc writes it: github-slugger, dashes collapsed and trimmed. */
function slug(heading: string, seen: Map<string, number>): string {
  const text = heading
    .replace(/`([^`]*)`/g, "$1")
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/[*_]{1,2}([^*_]+)[*_]{1,2}/g, "$1")
    .trim()
    .toLowerCase();
  let base = text.replace(/[^\p{L}\p{M}\p{N}\p{Pc} -]/gu, "").replace(/ /g, "-");
  const n = seen.get(base);
  seen.set(base, (n ?? -1) + 1);
  if (n !== undefined) base = `${base}-${n + 1}`;
  return base.replace(/-+/g, "-").replace(/^-|-$/g, "").replace(/^(\d)/, "_$1");
}

function headings(text: string): Set<string> {
  const seen = new Map<string, number>();
  const ids = new Set<string>();
  let fence = "";
  for (const line of text.split("\n")) {
    const f = /^\s*(`{3,})/.exec(line);
    if (f) {
      if (!fence) fence = f[1];
      else if (line.trim().startsWith(fence)) fence = "";
      continue;
    }
    if (fence) continue;
    const h = /^#{1,6}\s+(.+?)\s*#*$/.exec(line);
    if (h) ids.add(slug(h[1], seen));
  }
  return ids;
}

function route(root: string, file: string): string {
  const rel = relative(join(root, "docs/content"), file).replace(/\.md$/, "");
  const parts = rel.split("/").map((s) => s.replace(/^\d+\./, "")).filter((s) => s !== "index");
  return "/" + parts.join("/");
}

function checkLinks(root: string, docs: Doc[]): string[] {
  const pages = new Map<string, Set<string> | null>();
  for (const d of docs) if (d.file.includes("/docs/content/")) pages.set(route(root, d.file), headings(d.text));
  for (const r of EXTRA_ROUTES) if (!pages.has(r)) pages.set(r, null);

  const errors: string[] = [];
  for (const d of docs) {
    const rel = relative(root, d.file);
    let fence = "";
    d.text.split("\n").forEach((line, i) => {
      const f = /^\s*(`{3,})/.exec(line);
      if (f) {
        if (!fence) fence = f[1];
        else if (line.trim().startsWith(fence)) fence = "";
        return;
      }
      if (fence) return;
      for (const m of line.matchAll(/\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g)) {
        let target = m[1];
        const at = `${rel}:${i + 1}: ${target}`;
        if (target.startsWith(SITE)) target = target.slice(SITE.length) || "/";
        else if (/^[a-z]+:/i.test(target) || target.startsWith("#")) continue;
        else if (!target.startsWith("/")) {
          const path = join(dirname(d.file), target.split("#")[0]);
          if (!existsSync(path)) errors.push(`${at} (no such file)`);
          continue;
        }
        const [path, anchor] = target.split("#");
        if (/\.\w+$/.test(path)) {
          // A static file: docs/public, or the screenshots `pnpm docs:generate` copies there (gitignored).
          if (!path.startsWith("/shots/") && !existsSync(join(root, "docs/public", path))) errors.push(`${at} (no such file in docs/public)`);
          continue;
        }
        const page = path.replace(/\/$/, "") || "/";
        if (!pages.has(page)) {
          errors.push(`${at} (no such page)`);
          continue;
        }
        const ids = pages.get(page);
        if (anchor && ids && !ids.has(anchor)) errors.push(`${at} (no heading #${anchor} on ${page})`);
      }
    });
  }
  return errors;
}

function checkSnippets(root: string, docs: Doc[]): { errors: string[]; count: number } {
  const dir = join(root, "node_modules/.cache/docs-lint");
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const all = docs.flatMap(fences);
  const where = new Map<string, Fence>();
  all.forEach((f) => {
    const name = `${relative(root, f.file).replace(/[^\w]+/g, "_")}_L${f.line}.${f.lang === "tsx" ? "tsx" : "ts"}`;
    where.set(name, f);
    // Each fence is its own module: top-level names never clash between fences.
    writeFileSync(join(dir, name), `${f.code}\nexport {};\n`);
  });
  const g = (p: string) => [join(root, "guest-js", p)];
  writeFileSync(
    join(dir, "tsconfig.json"),
    JSON.stringify({
      compilerOptions: {
        target: "es2022",
        module: "esnext",
        moduleResolution: "bundler",
        strict: true,
        noEmit: true,
        skipLibCheck: true,
        types: [],
        jsx: "react-jsx",
        jsxImportSource: "tauri-plugin-widgets-api",
        paths: {
          "tauri-plugin-widgets-api": g("index.ts"),
          "tauri-plugin-widgets-api/jsx": g("jsx.ts"),
          "tauri-plugin-widgets-api/jsx-runtime": g("jsx-runtime.ts"),
          "tauri-plugin-widgets-api/jsx-dev-runtime": g("jsx-dev-runtime.ts"),
          "tauri-plugin-widgets-api/dev": g("dev.ts"),
        },
      },
      include: ["*.ts", "*.tsx"],
    }),
  );
  const tsc = join(root, "node_modules/.bin/tsc");
  const r = spawnSync(tsc, ["-p", join(dir, "tsconfig.json"), "--pretty", "false"], { encoding: "utf8" });
  const errors: string[] = [];
  for (const line of `${r.stdout}${r.stderr}`.split("\n")) {
    const m = /^(?:.*\/)?([^/(]+)\((\d+),\d+\): (.*)$/.exec(line);
    const f = m && where.get(m[1]);
    if (f && m) errors.push(`${relative(root, f.file)}:${f.line + Number(m[2])}: ${m[3]}`);
    else if (line.trim()) errors.push(line);
  }
  if (r.status !== 0 && errors.length === 0) errors.push(`tsc exited ${r.status}`);
  return { errors, count: all.length };
}

export const docsLintCommand = defineCommand({
  meta: {
    name: "docs-lint",
    description: "Type-check ts/tsx fences and check internal links in docs/content, README.md and skills/",
  },
  async run() {
    const root = repoRoot();
    const docs = loadDocs(root);
    const links = checkLinks(root, docs);
    const snippets = checkSnippets(root, docs);
    for (const e of links) console.error(`link  ${e}`);
    for (const e of snippets.errors) console.error(`ts    ${e}`);
    const n = links.length + snippets.errors.length;
    console.log(`${docs.length} pages, ${snippets.count} ts/tsx fences: ${n === 0 ? "OK" : `${n} problem(s)`}`);
    if (n > 0) process.exit(1);
  },
});
