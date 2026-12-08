import { test, expect, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import {
  CASE_FILTER,
  FIXED_NOW_MS,
  GOLDEN_RECORD,
  GOLDEN_RECORD_ALL,
  GOLDEN_STRICT,
  goldenPath,
  goldenPlatform,
  loadCases,
  outPaths,
} from "./cases.js";
import {
  SIZE_VIEWPORTS,
  UPDATE_SNAPSHOTS,
  assertNoLiteralNullText,
  diffTrees,
  geometryPath,
  normalizeTree,
  pixelMismatch,
  settledShot,
  widgetHtmlUrl,
  type GeometryNode,
} from "./helpers.js";

async function stubTauri(page: Page, fixture: unknown, theme: string) {
  await page.addInitScript((fixedNow) => {
    Date.now = () => fixedNow;
  }, FIXED_NOW_MS);

  await page.addInitScript((th) => {
    document.documentElement.dataset.theme = th;
    document.documentElement.style.colorScheme = th === "light" ? "light" : "dark";
  }, theme);

  await page.addInitScript((cfg) => {
    (window as unknown as { __FIXTURE__: unknown }).__FIXTURE__ = cfg;
    const listeners: Record<string, Array<(e: unknown) => void>> = {};
    (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
      invoke: (cmd: string) => {
        if (String(cmd).includes("get_widget_config")) {
          return Promise.resolve((window as unknown as { __FIXTURE__: unknown }).__FIXTURE__);
        }
        if (String(cmd).includes("listen")) {
          return Promise.resolve(1);
        }
        return Promise.resolve(null);
      },
      transformCallback: (f: (e: unknown) => void) => {
        const id = Object.keys(listeners).length + 1;
        listeners[String(id)] = [f];
        return id;
      },
      metadata: { currentWindow: { label: "test" } },
    };
  }, fixture);
}

async function dumpTree(page: Page): Promise<GeometryNode> {
  return page.evaluate(() => {
    const isChrome = (el: Element) => el.id === "drag-handle" || el.id === "close-btn";
    const walk = (el: Element): {
      kind: string;
      rect: [number, number, number, number];
      text: string | null;
      px: number | null;
      color: string | null;
      children: ReturnType<typeof walk>[];
    } => {
      const r = el.getBoundingClientRect();
      const cs = getComputedStyle(el);
      const text = el.children.length === 0 ? (el.textContent || "").trim() || null : null;
      return {
        kind: el.tagName.toLowerCase(),
        rect: [r.x | 0, r.y | 0, r.width | 0, r.height | 0],
        text,
        px: text ? parseFloat(cs.fontSize) || null : null,
        color: text ? cs.color : null,
        children: [...el.children].filter((c) => !isChrome(c)).map(walk),
      };
    };
    const root = document.getElementById("root");
    if (!root) throw new Error("#root missing");
    const content =
      [...root.children].find((c) => !isChrome(c) && !c.classList.contains("w-empty")) ||
      [...root.children].find((c) => !isChrome(c));
    if (!content) throw new Error("no content under #root");
    return walk(content);
  });
}

async function waitForRender(page: Page) {
  await page.waitForFunction(() => {
    const root = document.getElementById("root");
    if (!root) return false;
    if (root.querySelector(".w-err")) return true;
    if (root.querySelector(".w-empty")) return false;
    return root.children.length > 0;
  });
  const err = await page.locator(".w-err").count();
  if (err) {
    const msg = await page.locator(".w-err").innerText();
    throw new Error(`widget render error: ${msg}`);
  }
}

const cases = loadCases(CASE_FILTER);
if (GOLDEN_RECORD && !CASE_FILTER && !GOLDEN_RECORD_ALL) {
  throw new Error("GOLDEN_RECORD=1 requires CASE=<name> (one case at a time)");
}

// Corpus: every tests/cases/*.json renders to its geometry golden and its pixel golden.
for (const c of cases) {
  test(`visual ${c.name}`, async ({ page }) => {
    const fixture = JSON.parse(fs.readFileSync(c.fixturePath, "utf8"));
    const vp = SIZE_VIEWPORTS[c.size] ?? SIZE_VIEWPORTS.small;
    await page.setViewportSize(vp);
    await stubTauri(page, fixture, c.theme);
    await page.goto(widgetHtmlUrl(c.size, c.theme));
    await waitForRender(page);

    const raw = await dumpTree(page);
    const tree = normalizeTree(raw);
    expect(tree).not.toBeNull();
    assertNoLiteralNullText(tree!);

    if (c.name.includes("null-fields")) {
      const html = await page.content();
      expect(html).not.toMatch(/>\s*null\s*</);
    }

    const expectedGeom = geometryPath(c.fixture, c.size, "desktop");
    await page.addStyleTag({
      content: `#drag-handle,#close-btn{display:none!important}`,
    });

    // Geometry Level-1: still updatable via UPDATE_SNAPSHOTS (bulk ok for geometry).
    // Skip compare when recording pixels — glyph/text changes fail text-leaf asserts first.
    // `*.desktop.json` are the macOS etalon (Android is diffed against them): other hosts'
    // fonts move text leaves by a few px, so there the pixel golden alone gates layout.
    const geometryHost = goldenPlatform() === "desktop";
    if (UPDATE_SNAPSHOTS && geometryHost) {
      fs.mkdirSync(path.dirname(expectedGeom), { recursive: true });
      fs.writeFileSync(expectedGeom, JSON.stringify(tree, null, 2) + "\n");
    } else if (!GOLDEN_RECORD && geometryHost && fs.existsSync(expectedGeom)) {
      const expected = JSON.parse(fs.readFileSync(expectedGeom, "utf8")) as GeometryNode;
      const errs = diffTrees(tree!, expected, 2);
      expect(errs, errs.join("\n")).toEqual([]);
    }

    const png = await settledShot(page);
    const golden = goldenPath(c.name);
    const outs = outPaths(c.name);

    if (GOLDEN_RECORD) {
      fs.mkdirSync(path.dirname(golden), { recursive: true });
      fs.writeFileSync(golden, png);
      return;
    }

    if (!fs.existsSync(golden)) {
      if (GOLDEN_STRICT) {
        fs.mkdirSync(outs.dir, { recursive: true });
        fs.writeFileSync(outs.actual, png);
        throw new Error(
          `missing golden ${path.relative(process.cwd(), golden)} (actual → ${outs.actual}); ` +
            `record it: GOLDEN_RECORD=1 CASE=${c.name}`,
        );
      }
      test.info().annotations.push({
        type: "note",
        description: `no golden yet: ${golden} (GOLDEN_RECORD=1 CASE=${c.name})`,
      });
      return;
    }

    const expectedPng = fs.readFileSync(golden);
    const { frac, diff } = await pixelMismatch(expectedPng, png);
    if (frac > 0.02) {
      fs.mkdirSync(outs.dir, { recursive: true });
      fs.writeFileSync(outs.actual, png);
      if (diff) fs.writeFileSync(outs.diff, diff);
      expect(frac, `pixel mismatch ${c.name}: ${(frac * 100).toFixed(2)}% → ${outs.dir}`).toBeLessThanOrEqual(
        0.02,
      );
    }
  });
}

// Given a medium widget whose row holds a 2-column grid and a plain line chart (the Social
// preset), When it renders, Then they split the row equally: the line chart is a GeometryReader
// in WidgetKit, flexible like the grid. Its `width:100%` used to take the most of the row
// (Chromium 209 of 322 px; WebKitGTK squeezed the grid to ~25 px).
test("row: a plain line chart shares an hstack with a flexible grid", async ({ page }) => {
  const cell = (n: string) => ({ type: "vstack", padding: 8, children: [{ type: "text", content: n, fontSize: 14 }] });
  const cfg = {
    version: 1,
    medium: {
      type: "hstack",
      padding: 14,
      spacing: 10,
      children: [
        { type: "grid", columns: 2, spacing: 8, children: [cell("12.4K"), cell("8,291"), cell("45.2K"), cell("342")] },
        { type: "chart", chartType: "line", chartData: [{ label: "a", value: 1 }, { label: "b", value: 3 }, { label: "c", value: 2 }] },
      ],
    },
  };
  await page.setViewportSize(SIZE_VIEWPORTS.medium);
  await stubTauri(page, cfg, "dark");
  await page.goto(widgetHtmlUrl("medium", "dark"));
  const row = (await page.getByText("12.4K").evaluate((e) => {
    const grid = e.closest("[style*='grid-template-columns']")!.getBoundingClientRect();
    const svg = document.querySelector("svg")!.getBoundingClientRect();
    return { grid: grid.width, chart: svg.width };
  }))!;
  expect(Math.abs(row.grid - row.chart), JSON.stringify(row)).toBeLessThanOrEqual(2);
});

// Given a centred column (Weather medium: icon, temperature), When it renders, Then the text
// sits in the middle like the icon: it spanned the column with leading alignment.
test("column: a centred vstack centres its text", async ({ page }) => {
  const cfg = {
    version: 1,
    medium: {
      type: "hstack",
      padding: 14,
      children: [
        { type: "vstack", alignment: "center", flex: 1, children: [{ type: "text", content: "69.1°", fontSize: 36 }] },
        { type: "vstack", flex: 1, children: [{ type: "text", content: "Wed", fontSize: 12 }] },
      ],
    },
  };
  await page.setViewportSize(SIZE_VIEWPORTS.medium);
  await stubTauri(page, cfg, "dark");
  await page.goto(widgetHtmlUrl("medium", "dark"));
  const mid = (t: string) =>
    page.getByText(t).evaluate((e) => {
      const r = document.createRange();
      r.selectNodeContents(e);
      const g = r.getBoundingClientRect();
      const col = e.parentElement!.getBoundingClientRect();
      return { glyphs: g.left + g.width / 2 - col.left, column: col.width / 2, left: g.left - col.left };
    });
  const temp = await mid("69.1°");
  expect(Math.abs(temp.glyphs - temp.column), JSON.stringify(temp)).toBeLessThanOrEqual(2);
  // An unaligned column keeps leading text.
  expect((await mid("Wed")).left).toBeLessThanOrEqual(1);
});

// Given Upcoming Payments medium (a grid of rows: a badge zstack, a leading name column with
// flex 1, an amount), When it renders, Then the names line up after their badges and the
// amounts at their cells' edge: the badge spanned like a card and shared the row.
test("grid: a badge row spans its cell, the name follows the badge", async ({ page }) => {
  const cfg = JSON.parse(fs.readFileSync(path.join(process.cwd(), "tests/fixtures/presets/upcoming-payments.json"), "utf8"));
  await page.setViewportSize(SIZE_VIEWPORTS.medium);
  await stubTauri(page, cfg, "dark");
  await page.goto(widgetHtmlUrl("medium", "dark"));
  const box = (t: string) =>
    page.getByText(t, { exact: true }).evaluate((e) => {
      const r = document.createRange();
      r.selectNodeContents(e);
      const g = r.getBoundingClientRect();
      return { left: g.left, right: g.right };
    });
  const s = await box("Streaming"), m = await box("Music Plus");
  expect(Math.abs(s.left - m.left), JSON.stringify({ s, m })).toBeLessThanOrEqual(1);
  const a = await box("$12.50"), b = await box("$4.99");
  expect(Math.abs(a.right - b.right), JSON.stringify({ a, b })).toBeLessThanOrEqual(1);
});

// Given a bar chart with a fixed frame (the Music island's 46 × 22 equalizer), When it renders,
// Then its bars stay inside the frame: they used to keep their 60 px scale and stick out above it.
test("chart: bars fit a bar chart's fixed frame", async ({ page }) => {
  const eq = Array.from({ length: 7 }, (_, i) => ({ label: String(i), value: 30 + i * 10 }));
  const cfg = {
    version: 1,
    small: {
      type: "vstack",
      children: [
        { type: "chart", chartType: "bar", chartData: eq, showXAxis: false, showYAxis: false, yMin: 0, yMax: 100, frame: { width: 46, height: 22 } },
      ],
    },
  };
  await page.setViewportSize(SIZE_VIEWPORTS.small);
  await stubTauri(page, cfg, "dark");
  await page.goto(widgetHtmlUrl("small", "dark"));
  await waitForRender(page);
  const r = await page.evaluate(() => {
    const bars = [...document.querySelectorAll<HTMLElement>("#root div")].filter((e) => e.style.borderRadius === "2px");
    const box = bars[0].parentElement!.parentElement!.getBoundingClientRect();
    return { top: box.top, bottom: box.bottom, tallest: Math.max(...bars.map((b) => b.getBoundingClientRect().height)), n: bars.length };
  });
  expect(r.n).toBe(7);
  expect(Math.round(r.bottom - r.top)).toBe(22);
  // value 90 of 100: 90 % of the frame.
  expect(Math.abs(r.tallest - 22 * 0.9), JSON.stringify(r)).toBeLessThanOrEqual(1);
});

// Given an unframed circular gauge in a slot smaller than its 56 px default ring (a 50 px watch
// circular, a 40 px cell), with and without a label, When it renders, Then the ring is a circle
// inside the slot that fills it (the label below it, inside too); with room it stays 56 px.
test("gauge: an unframed ring fits a smaller slot", async ({ page }) => {
  const gauge = (label?: string) => ({ type: "gauge", value: 0.75, ...(label ? { label } : {}) });
  const slot = (side: number, label?: string) => ({
    type: "vstack",
    frame: { width: side, height: side },
    background: "#010203",
    children: [gauge(label)],
  });
  const cfg = {
    version: 1,
    small: { type: "vstack", alignment: "leading", spacing: 4, children: [slot(50), slot(40), slot(50, "CPU")] },
    medium: { type: "vstack", children: [gauge()] },
  };
  await stubTauri(page, cfg, "dark");
  const measure = () =>
    page.evaluate(() =>
      [...document.querySelectorAll("#root svg")].map((s) => {
        const r = s.getBoundingClientRect();
        let slot = s.parentElement!;
        while (slot.parentElement && getComputedStyle(slot).backgroundColor !== "rgb(1, 2, 3)") slot = slot.parentElement;
        const b = slot.getBoundingClientRect();
        const label = [...slot.querySelectorAll("div")].find((d) => d.textContent === "CPU" && !d.children.length);
        const l = label?.getBoundingClientRect();
        return {
          ring: [r.left, r.top, r.width, r.height],
          slot: [b.left, b.top, b.width, b.height],
          label: l ? [l.top, l.bottom] : null,        };
      }),
    );
  await page.setViewportSize(SIZE_VIEWPORTS.small);
  await page.goto(widgetHtmlUrl("small", "dark"));
  await waitForRender(page);
  const got = await measure();
  expect(got.length).toBe(3);
  for (const [i, side] of [50, 40, 50].entries()) {
    const g = got[i];
    const [rx, ry, rw, rh] = g.ring;
    const [sx, sy, sw, sh] = g.slot;
    const m = JSON.stringify(g);
    expect(Math.abs(rw - rh), m).toBeLessThanOrEqual(1);
    expect(sw, m).toBeCloseTo(side, 0);
    expect(rx, m).toBeGreaterThanOrEqual(sx - 0.5);
    expect(ry, m).toBeGreaterThanOrEqual(sy - 0.5);
    expect(rx + rw, m).toBeLessThanOrEqual(sx + sw + 0.5);
    expect(ry + rh, m).toBeLessThanOrEqual(sy + sh + 0.5);
    if (g.label) {
      expect(g.label[0], m).toBeGreaterThanOrEqual(ry + rh - 0.5);
      expect(g.label[1], m).toBeLessThanOrEqual(sy + sh + 0.5);
    } else {
      expect(rw, m).toBeGreaterThanOrEqual(side - 2);
    }
  }
  await page.setViewportSize(SIZE_VIEWPORTS.medium);
  await page.goto(widgetHtmlUrl("medium", "dark"));
  await waitForRender(page);
  const wide = await measure();
  expect(wide[0].ring.slice(2), JSON.stringify(wide)).toEqual([56, 56]);
});

// Keep discovery smoke if cases empty (misconfigured checkout).
test("cases corpus non-empty", () => {
  expect(loadCases().length, "tests/cases/*.json missing").toBeGreaterThan(0);
});
