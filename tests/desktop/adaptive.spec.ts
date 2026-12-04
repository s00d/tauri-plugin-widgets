import { test, expect } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { CASE_FILTER, GOLDEN_RECORD, GOLDEN_RECORD_ALL, GOLDEN_STRICT, OUT_ROOT, goldenPlatform, loadCases } from "./cases.js";
import { GOLDEN_ROOT, REPO_ROOT, SIZE_VIEWPORTS, pixelMismatch, settledShot } from "./helpers.js";

// Windows Widgets Board stand-in: the committed Adaptive Card snapshots rendered by the
// official JS renderer (adaptivecards 3.0.6) with the Board's own HostConfig samples.
const SNAPSHOTS = path.join(REPO_ROOT, "tests/snapshots/adaptive");
const AC_JS = path.join(REPO_ROOT, "node_modules/adaptivecards/dist/adaptivecards.min.js");
const hostConfig = (theme: string) =>
  JSON.parse(fs.readFileSync(path.join(REPO_ROOT, `tests/desktop/hostconfig/widget-${theme === "light" ? "light" : "dark"}.json`), "utf8"));
const golden = (name: string) => path.join(GOLDEN_ROOT, "windows-js", goldenPlatform(), `${name}.png`);
const outDir = path.join(OUT_ROOT, "windows-js", goldenPlatform());

if (GOLDEN_RECORD && !CASE_FILTER && !GOLDEN_RECORD_ALL) {
  throw new Error("GOLDEN_RECORD=1 requires CASE=<name> (one case at a time)");
}

const cases = loadCases(CASE_FILTER).filter((c) => fs.existsSync(path.join(SNAPSHOTS, `${c.name}.json`)));

// Corpus: every case with an Adaptive Card snapshot renders to its windows-js pixel golden.
for (const c of cases) {
  test(`adaptive ${c.name}`, async ({ page }) => {
    const card = JSON.parse(fs.readFileSync(path.join(SNAPSHOTS, `${c.name}.json`), "utf8"));
    await page.setViewportSize(SIZE_VIEWPORTS[c.size] ?? SIZE_VIEWPORTS.small);
    // Offline: a remote image (v2-shapes' invalid.invalid) is a broken image on every run.
    await page.route(/^https?:/, (r) => r.abort());
    await page.setContent(`<!doctype html><body style="margin:0"><div id="root"></div></body>`);
    await page.addScriptTag({ path: AC_JS });
    const errors = await page.evaluate(
      ([json, hc]) => {
        const AC = (window as unknown as { AdaptiveCards: any }).AdaptiveCards;
        const ctx = new AC.SerializationContext(AC.Versions.v1_5);
        const ac = new AC.AdaptiveCard();
        ac.hostConfig = new AC.HostConfig(hc);
        ac.parse(json, ctx);
        document.getElementById("root")!.appendChild(ac.render());
        return Array.from({ length: ctx.eventCount }, (_, i) => ctx.getEventAt(i).message as string);
      },
      [card, hostConfig(c.theme)],
    );
    expect(errors).toEqual([]);

    const png = await settledShot(page);
    const file = golden(c.name);
    if (GOLDEN_RECORD) {
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, png);
      return;
    }
    const actual = path.join(outDir, `${c.name}.actual.png`);
    if (!fs.existsSync(file)) {
      if (GOLDEN_STRICT) {
        fs.mkdirSync(outDir, { recursive: true });
        fs.writeFileSync(actual, png);
        throw new Error(`missing golden ${path.relative(REPO_ROOT, file)}; record it: GOLDEN_RECORD=1 CASE=${c.name}`);
      }
      test.info().annotations.push({ type: "note", description: `no golden yet: ${file} (GOLDEN_RECORD=1 CASE=${c.name})` });
      return;
    }
    const { frac, diff } = await pixelMismatch(fs.readFileSync(file), png);
    if (frac > 0.02) {
      fs.mkdirSync(outDir, { recursive: true });
      fs.writeFileSync(actual, png);
      if (diff) fs.writeFileSync(path.join(outDir, `${c.name}.diff.png`), diff);
      expect(frac, `pixel mismatch ${c.name}: ${(frac * 100).toFixed(2)}% → ${outDir}`).toBeLessThanOrEqual(0.02);
    }
  });
}

test("adaptive corpus non-empty", () => {
  const all = loadCases().filter((c) => fs.existsSync(path.join(SNAPSHOTS, `${c.name}.json`)));
  expect(all.length, "no tests/snapshots/adaptive card for any case").toBeGreaterThanOrEqual(40);
});
