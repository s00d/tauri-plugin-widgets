/**
 * Compare out/windows/*.png against tests/golden/windows/*.png (same tol as desktop).
 * Usage: node tests/windows/compare.mjs [caseName]   (default: every golden)
 *
 * If no goldens exist, exits 0 with a manual-track note (WinUI3 VM required).
 */
import { readFileSync, existsSync, mkdirSync, writeFileSync, readdirSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

const __dirname = dirname(fileURLToPath(import.meta.url));
const root = join(__dirname, "../..");
const goldenDir = join(root, "tests/golden/windows");
// WINDOWS_OUT: the actuals' directory (tests point it at a temp copy).
const outDir = process.env.WINDOWS_OUT || join(root, "out/windows");
const TOL = 0.02;
const CHANNEL = 8;

const only = process.argv[2];

mkdirSync(outDir, { recursive: true });

const goldenFiles = existsSync(goldenDir)
  ? readdirSync(goldenDir).filter((f) => f.endsWith(".png"))
  : [];
// Every recorded golden, not a hand-picked few: a stale list hid 48 of 51 cases.
const names = only ? [only] : goldenFiles.map((f) => f.slice(0, -".png".length)).sort();
if (goldenFiles.length === 0) {
  console.log(
    "windows: no PNG goldens under tests/golden/windows/ — track is manual (WinUI3 VM). See docs/content/5.contributing/6.windows-surfaces.md",
  );
  process.exit(0);
}

// sharp is a dependency of the `scripts` workspace, not hoisted to the root (same as
// tests/desktop/render.spec.ts); a bare import failed with ERR_MODULE_NOT_FOUND.
const sharp = createRequire(join(root, "scripts/package.json"))("sharp");

async function mismatchFrac(aBuf, bBuf) {
  const a = await sharp(aBuf).ensureAlpha().raw().toBuffer({ resolveWithObject: true });
  const b = await sharp(bBuf).ensureAlpha().raw().toBuffer({ resolveWithObject: true });
  if (a.info.width !== b.info.width || a.info.height !== b.info.height) {
    return 1;
  }
  const n = a.data.length / 4;
  let bad = 0;
  for (let i = 0; i < a.data.length; i += 4) {
    for (let c = 0; c < 3; c++) {
      if (Math.abs(a.data[i + c] - b.data[i + c]) > CHANNEL) {
        bad++;
        break;
      }
    }
  }
  return bad / n;
}

const available = names.filter((name) => existsSync(join(goldenDir, `${name}.png`)));
let failed = 0;
for (const name of available) {
  const g = join(goldenDir, `${name}.png`);
  const a = join(outDir, `${name}.png`);
  if (!existsSync(a)) {
    console.error(`missing actual ${a} — run UTM shot -Mode visual or copy PNG to out/windows/`);
    failed++;
    continue;
  }
  const frac = await mismatchFrac(readFileSync(a), readFileSync(g));
  console.log(`${name}: mismatch=${frac.toFixed(4)}`);
  if (frac > TOL) {
    failed++;
    writeFileSync(join(outDir, `${name}.fail.txt`), `frac=${frac}\n`);
  }
}
if (only && available.length === 0) {
  console.error(`missing golden ${join(goldenDir, `${only}.png`)}`);
  failed++;
}
process.exit(failed ? 1 : 0);
