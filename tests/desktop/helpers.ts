import { expect, type Page } from "@playwright/test";
import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { pathToFileURL } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = path.resolve(__dirname, "../..");
export const FIXTURES_ROOT = path.join(REPO_ROOT, "tests/fixtures");
export const EXPECTED_GEOMETRY = path.join(REPO_ROOT, "tests/expected/geometry");
/** @deprecated Level-2 pixels live under tests/golden/ — kept for events PNGs. */
export const EXPECTED_PIXELS = path.join(REPO_ROOT, "tests/expected/pixels");
export const GOLDEN_ROOT = path.join(REPO_ROOT, "tests/golden");
export const WIDGET_HTML = path.join(REPO_ROOT, "widget.html");

export const SIZE_VIEWPORTS: Record<string, { width: number; height: number }> = {
  small: { width: 170, height: 170 },
  medium: { width: 360, height: 170 },
  large: { width: 360, height: 380 },
};

export type GeometryNode = {
  kind: string;
  rect: [number, number, number, number];
  text?: string | null;
  px?: number | null;
  color?: string | null;
  children?: GeometryNode[];
};

/** Walk fixture dirs and return { relPath, absPath, sizes } for each JSON. */
export function listFixtures(): Array<{ id: string; absPath: string; sizes: string[] }> {
  const out: Array<{ id: string; absPath: string; sizes: string[] }> = [];
  for (const folder of ["core", "bugs", "presets"]) {
    const dir = path.join(FIXTURES_ROOT, folder);
    if (!fs.existsSync(dir)) continue;
    for (const name of fs.readdirSync(dir).filter((f) => f.endsWith(".json")).sort()) {
      const absPath = path.join(dir, name);
      const raw = JSON.parse(fs.readFileSync(absPath, "utf8")) as Record<string, unknown>;
      const sizes = (["small", "medium", "large"] as const).filter((s) => raw[s] != null);
      if (sizes.length === 0) continue;
      out.push({ id: `${folder}/${name.replace(/\.json$/, "")}`, absPath, sizes: [...sizes] });
    }
  }
  return out;
}

export function widgetHtmlUrl(size: string, theme?: string): string {
  const base = pathToFileURL(WIDGET_HTML).href;
  const q = new URLSearchParams({ group: "g", widgetId: "w", size });
  if (theme === "light" || theme === "dark") q.set("theme", theme);
  return `${base}?${q.toString()}`;
}

export function geometryPath(id: string, size: string, platform: "desktop" | "android" = "desktop"): string {
  const safe = id.replace(/\//g, "__");
  return path.join(EXPECTED_GEOMETRY, `${safe}.${size}.${platform}.json`);
}

export function pixelPath(
  id: string,
  size: string,
  platform: "desktop" | "android" | "ios",
): string {
  const safe = id.replace(/\//g, "__");
  return path.join(EXPECTED_PIXELS, platform, `${safe}.${size}.png`);
}

/** Drop zero-size wrappers; round rects. */
export function normalizeTree(node: GeometryNode): GeometryNode | null {
  const kids = (node.children ?? [])
    .map(normalizeTree)
    .filter((c): c is GeometryNode => c != null);
  const [x, y, w, h] = node.rect.map((n) => Math.round(n)) as [number, number, number, number];
  if (w <= 0 && h <= 0 && kids.length === 0 && !node.text) return null;
  const out: GeometryNode = {
    kind: node.kind,
    rect: [x, y, w, h],
  };
  if (node.text != null && node.text !== "") out.text = node.text;
  if (node.px != null && !Number.isNaN(node.px)) out.px = Math.round(node.px);
  if (node.color) out.color = normalizeColor(node.color);
  if (kids.length) out.children = kids;
  return out;
}

function normalizeColor(c: string): string {
  const m = c.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)/i);
  if (m) {
    const hex = (n: string) => Number(n).toString(16).padStart(2, "0");
    return `#${hex(m[1])}${hex(m[2])}${hex(m[3])}`.toUpperCase();
  }
  if (c.startsWith("#")) return c.toUpperCase();
  return c;
}

export function assertNoLiteralNullText(node: GeometryNode): void {
  if (node.text === "null" || node.text === "undefined") {
    throw new Error(`Literal "${node.text}" text in geometry tree (${node.kind})`);
  }
  for (const c of node.children ?? []) assertNoLiteralNullText(c);
}

/** Compare trees with ±tol on rect components. */
export function diffTrees(
  a: GeometryNode,
  b: GeometryNode,
  tol = 2,
  path = "root",
): string[] {
  const errs: string[] = [];
  if (a.kind !== b.kind) errs.push(`${path}: kind ${a.kind} != ${b.kind}`);
  for (let i = 0; i < 4; i++) {
    if (Math.abs(a.rect[i] - b.rect[i]) > tol) {
      errs.push(`${path}: rect[${i}] ${a.rect[i]} vs ${b.rect[i]} (>${tol})`);
    }
  }
  if ((a.text ?? null) !== (b.text ?? null)) {
    errs.push(`${path}: text ${JSON.stringify(a.text)} != ${JSON.stringify(b.text)}`);
  }
  const ac = a.children ?? [];
  const bc = b.children ?? [];
  if (ac.length !== bc.length) {
    errs.push(`${path}: children ${ac.length} != ${bc.length}`);
  }
  const n = Math.min(ac.length, bc.length);
  for (let i = 0; i < n; i++) {
    errs.push(...diffTrees(ac[i], bc[i], tol, `${path}/${ac[i].kind}[${i}]`));
  }
  return errs;
}

export const UPDATE_SNAPSHOTS =
  process.env.UPDATE_SNAPSHOTS === "1" || process.argv.includes("--update-snapshots");

/**
 * The render is done when the page says so: fonts loaded, images decoded, every finite
 * animation / transition finished, then two frames painted. No polling, no deadline: the
 * shot taken after that must equal a second one, else the render is not deterministic (a bug).
 */
export async function settledShot(page: Page): Promise<Buffer> {
  await page.evaluate(async () => {
    await document.fonts.ready;
    await Promise.all([...document.images].map((i) => i.decode().catch(() => undefined)));
    const finite = document.getAnimations().filter((a) => a.effect?.getComputedTiming().endTime !== Infinity);
    await Promise.all(finite.map((a) => a.finished.catch(() => undefined)));
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  });
  const loc = page.locator("#root");
  const first = await loc.screenshot({ omitBackground: true });
  const second = await loc.screenshot({ omitBackground: true });
  expect(second.equals(first), "#root changed between two shots after the render settled").toBe(true);
  return first;
}

// sharp is a dependency of the `scripts` workspace (audit sheets); load it from there. A
// missing sharp must fail loudly: a byte-compare fallback made every 1-pixel change "100%".
const sharp = createRequire(path.join(REPO_ROOT, "scripts/package.json"))("sharp") as typeof import("sharp");

export async function pixelMismatch(a: Buffer, b: Buffer): Promise<{ frac: number; diff?: Buffer }> {
  {
    const ia = sharp(a).ensureAlpha().raw();
    const ib = sharp(b).ensureAlpha().raw();
    const [ma, mb] = await Promise.all([ia.metadata(), ib.metadata()]);
    if (ma.width !== mb.width || ma.height !== mb.height) {
      return { frac: 1 };
    }
    const [pa, pb] = await Promise.all([ia.toBuffer(), ib.toBuffer()]);
    const n = pa.length / 4;
    let bad = 0;
    const diff = Buffer.alloc(pa.length);
    for (let i = 0; i < pa.length; i += 4) {
      const dr = Math.abs(pa[i] - pb[i]);
      const dg = Math.abs(pa[i + 1] - pb[i + 1]);
      const db = Math.abs(pa[i + 2] - pb[i + 2]);
      const da = Math.abs(pa[i + 3] - pb[i + 3]);
      const hit = Math.max(dr, dg, db, da) > 8;
      if (hit) bad++;
      diff[i] = hit ? 255 : 20;
      diff[i + 1] = hit ? 0 : 20;
      diff[i + 2] = hit ? 255 : 20;
      diff[i + 3] = 255;
    }
    const diffPng = await sharp(diff, {
      raw: { width: ma.width!, height: ma.height!, channels: 4 },
    })
      .png()
      .toBuffer();
    return { frac: bad / n, diff: diffPng };
  }
}
