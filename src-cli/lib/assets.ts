/**
 * `--asset <file>`: SVG / PNG files copied into a widget extension's asset catalog as
 * `<stem>.imageset`, so the image element can draw them with `asset: "<stem>"`.
 */
import { existsSync, readdirSync } from "node:fs";
import { basename, extname, join, resolve } from "node:path";
import { copyFile, remove, writeFile } from "./writer.js";

/** Asset names: also valid Android drawable names after lowercasing and `-` → `_`. */
const NAME = /^[A-Za-z][A-Za-z0-9_-]*$/;
const KINDS = new Set([".svg", ".png"]);
const XCODE_INFO = { author: "xcode", version: 1 };

export interface Asset {
  name: string;
  file: string;
  ext: string;
}

/** Check every file before anything is written; throws with the first problem. */
export function parseAssets(files: string[], cwd = process.cwd()): Asset[] {
  const seen = new Map<string, string>();
  return files.map((f) => {
    const file = resolve(cwd, f);
    const ext = extname(file).toLowerCase();
    const name = basename(file, extname(file));
    if (!KINDS.has(ext)) throw new Error(`--asset ${f}: only .svg and .png are supported`);
    if (!existsSync(file)) throw new Error(`--asset ${f}: file not found`);
    if (!NAME.test(name)) {
      throw new Error(`--asset ${f}: name "${name}" must start with a letter and use only A-Z a-z 0-9 _ -`);
    }
    const dup = seen.get(name.toLowerCase());
    if (dup) throw new Error(`--asset ${f}: name "${name}" is already used by ${dup}`);
    seen.set(name.toLowerCase(), f);
    return { name, file, ext };
  });
}

/** Every `--asset <file>` / `--asset=<file>` (citty keeps only the last value of a repeated flag). */
export function assetFlags(rawArgs: string[]): string[] {
  const out: string[] = [];
  rawArgs.forEach((a, i) => {
    if (a === "--asset" && rawArgs[i + 1] !== undefined) out.push(rawArgs[i + 1]);
    else if (a.startsWith("--asset=")) out.push(a.slice("--asset=".length));
  });
  return out;
}

export const assetArg = {
  asset: {
    type: "string",
    description: "SVG / PNG for the extension's asset catalog as <file stem>.imageset (repeatable)",
  },
} as const;

export function imagesetContents(a: Asset): string {
  const contents: Record<string, unknown> = {
    images: [{ filename: `${a.name}${a.ext}`, idiom: "universal" }],
    info: XCODE_INFO,
  };
  // Single-scale vector: Xcode keeps the SVG and rasterizes at any size.
  if (a.ext === ".svg") contents.properties = { "preserves-vector-representation": true };
  return JSON.stringify(contents, null, 2) + "\n";
}

/** Write `catalog/<name>.imageset` for each asset. Re-running with the same files changes nothing. */
export function writeAssets(catalog: string, assets: Asset[]): void {
  if (!assets.length) return;
  writeFile(join(catalog, "Contents.json"), JSON.stringify({ info: XCODE_INFO }, null, 2) + "\n");
  for (const a of assets) {
    const set = join(catalog, `${a.name}.imageset`);
    const image = `${a.name}${a.ext}`;
    // Same stem, other format from an earlier run: the catalog must hold one image only.
    if (existsSync(set)) {
      for (const old of readdirSync(set)) if (old !== image && old !== "Contents.json") remove(join(set, old));
    }
    copyFile(a.file, join(set, image));
    writeFile(join(set, "Contents.json"), imagesetContents(a));
    console.log(`  Asset ${a.name} → ${basename(catalog)}/${a.name}.imageset`);
  }
}
