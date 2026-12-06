// Desktop live-activity island page (`widget.html?widgetId=activity.__island__`):
// compact pill around a notch, hover → expanded regions, taps report `activity.<id>`.
// The view mirrors Rust `island::View` for a 14" MacBook Pro notch (185 × 32).
import { test, expect, type Page } from "@playwright/test";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { REPO_ROOT, WIDGET_HTML } from "./helpers.js";

// One activity as Rust `island::ViewActivity` sends it: the request as sent (its region
// fields are drawn by the page, ADR 0012 K3) and no template.
const activity = (id: string, extra: Record<string, unknown> = {}) => ({
  id,
  group: "g",
  widgetId: `activity.${id}`,
  request: {
    id,
    title: "Build",
    keylineTint: "#34c759",
    compactLeading: { type: "image", systemName: "hammer", size: 15, color: "#34c759" },
    compactTrailing: { type: "text", content: "42%", fontSize: 13, fontWeight: "semibold", color: "#34c759" },
    minimal: { type: "image", systemName: "circle.fill", size: 15 },
    islandLeading: { type: "text", content: "Build", fontSize: 14, fontWeight: "semibold" },
    islandTrailing: { type: "text", content: "42%", fontSize: 14 },
    layout: {
      type: "vstack",
      spacing: 6,
      padding: 12,
      children: [
        { type: "text", content: "Compiling tauri-plugin-widgets", fontSize: 13 },
        { type: "progress", value: 0.42, tint: "#34c759" },
        { type: "button", label: "Stop", action: "stop" },
      ],
    },
    ...extra,
  },
});

const VIEW = {
  expanded: false,
  flush: true,
  gap: 185,
  band: 32,
  compact: [329, 32],
  expandedSize: [400, 164],
  minimal: [] as number[],
  activities: [activity("build")],
};

async function stub(page: Page, view: unknown) {
  await page.addInitScript((v) => {
    const w = window as unknown as Record<string, unknown> & {
      __CALLS__: Array<{ cmd: string; args: Record<string, unknown> }>;
    };
    w.__CALLS__ = [];
    let current = JSON.parse(JSON.stringify(v));
    w.__TAURI_INTERNALS__ = {
      invoke: (cmd: string, args: Record<string, unknown> = {}) => {
        w.__CALLS__.push({ cmd, args });
        if (cmd.endsWith("activity_island")) {
          if (typeof args.expanded === "boolean") current = { ...current, expanded: args.expanded };
          // As Rust `Island::fit_body`: the body below the band stays in 40..=240.
          if (typeof args.expandedHeight === "number") {
            const body = Math.min(240, Math.max(40, (args.expandedHeight as number) - current.band));
            current = { ...current, expandedSize: [current.expandedSize[0], current.band + body] };
          }
          return Promise.resolve(current);
        }
        return Promise.resolve(null);
      },
      transformCallback: () => 1,
      metadata: { currentWindow: { label: "activity-_island" } },
    };
  }, view);
}

function islandUrl(): string {
  const q = new URLSearchParams({ group: "g", widgetId: "activity.__island__", size: "medium" });
  return `${pathToFileURL(WIDGET_HTML).href}?${q}`;
}

const shot = (name: string) => path.join(REPO_ROOT, "test-results", "island", name);

// Given an island with one activity, When the cursor enters, taps Stop and leaves, Then the
// pill expands, the tap reports `activity.build`, and the pill collapses before the window shrinks.
test("island: compact pill wraps the notch, hover expands, taps report activity id", async ({ page }) => {
  await page.clock.install({ time: 1_000_000 });
  await page.setViewportSize({ width: 400, height: 164 });
  await stub(page, VIEW);
  await page.goto(islandUrl());
  const pill = page.locator(".isl");
  await expect(pill).toHaveCSS("width", "329px");
  await expect(pill).toHaveCSS("height", "32px");
  // Square top corners at the notch, keyline as an inset outline.
  await expect(pill).toHaveCSS("border-top-left-radius", "0px");
  expect(await pill.evaluate((e) => getComputedStyle(e).boxShadow)).toContain("inset");
  const pct = page.locator(".layer.c").getByText("42%");
  await expect(pct).toBeVisible();
  // Compact regions sit on the band's middle line, not pinned to its top.
  const tb = (await pct.boundingBox())!;
  expect(Math.abs(tb.y + tb.height / 2 - 16)).toBeLessThanOrEqual(2);
  await page.screenshot({ path: shot("compact.png"), omitBackground: true });

  await pill.hover();
  await expect(pill).toHaveClass(/open/);
  await expect(pill).toHaveCSS("width", "400px");
  await expect(page.locator(".layer.x").getByText("Compiling tauri-plugin-widgets")).toBeVisible();
  // The pill's own transitions end (no fixed wait), then the shot.
  await pill.evaluate((e) => Promise.all(e.getAnimations({ subtree: true }).map((a) => a.finished)));
  await page.screenshot({ path: shot("expanded.png"), omitBackground: true });

  await page.locator(".layer.x").getByText("Stop").click();
  const calls = await page.evaluate(() => (window as unknown as { __CALLS__: unknown[] }).__CALLS__);
  expect(calls).toContainEqual({ cmd: "plugin:widgets|activity_island", args: { expanded: true } });
  expect(calls).toContainEqual(
    expect.objectContaining({
      cmd: "plugin:widgets|widget_action",
      args: expect.objectContaining({ action: "stop", widgetId: "activity.build" }),
    }),
  );

  // Leaving the window collapses the pill after 150 ms, then gives the room back to the host
  // after the 320 ms move: driven by the paused page clock, not by waiting.
  const open = () => pill.evaluate((e) => e.classList.contains("open"));
  const shrinks = () =>
    page.evaluate(() => (window as unknown as { __CALLS__: Array<{ args: { expanded?: boolean } }> }).__CALLS__.filter((c) => c.args.expanded === false).length);
  // The page clock started at 1_000_000 and runs with real time, which the test's own 30 s
  // timeout bounds: 1_000_000 + 30_000 is always still ahead. (`Date.now() + 1` read from the
  // page was already past when `pauseAt` ran on a busy machine: "Cannot fast-forward to the past".)
  await page.clock.pauseAt(1_000_000 + 30_000);
  await page.mouse.move(399, 160);
  await page.dispatchEvent("html", "mouseleave");
  await page.clock.runFor(149);
  expect(await open()).toBe(true);
  await page.clock.runFor(1);
  expect(await open()).toBe(false);
  expect(await shrinks()).toBe(0);
  await page.clock.runFor(320);
  expect(await shrinks()).toBe(1);
});

// Given two activities on a floating island, When it renders and the minimal circle is
// clicked, Then the older one is a circle 6 px from the pill and the click asks to focus it.
test("island: older activities are minimal circles; a click focuses them", async ({ page }) => {
  await page.setViewportSize({ width: 220 + 2 * 38, height: 32 });
  const plain = {
    ...VIEW,
    flush: false,
    gap: 36,
    compact: [180, 32],
    expandedSize: [400, 164],
    minimal: [180 / 2 + 6 + 16],
    activities: [activity("build"), activity("timer")],
  };
  await stub(page, plain);
  await page.goto(islandUrl());
  const pill = page.locator(".isl");
  // Floating pill: fully rounded.
  await expect(pill).toHaveCSS("border-top-left-radius", "16px");
  const mini = page.locator(".mini");
  await expect(mini).toHaveCount(1);
  // A black circle, not only its icon (the widget host's transparent background won once).
  await expect(mini).toHaveCSS("background-color", "rgb(0, 0, 0)");
  const pb = (await pill.boundingBox())!;
  const mb = (await mini.boundingBox())!;
  expect(Math.round(mb.x - (pb.x + pb.width))).toBe(6);
  await page.screenshot({ path: shot("minimal.png"), omitBackground: true });
  await mini.click();
  const calls = await page.evaluate(() => (window as unknown as { __CALLS__: Array<{ args: unknown }> }).__CALLS__);
  expect(calls.map((c) => c.args)).toContainEqual({ focus: "timer" });
});

// Given an expanded floating island whose leading region is a title over a subtitle,
// When it renders, Then both lines are whole: inside the pill, clear of its rounded corner
// and of each other (the 32 px band clipped the subtitle and pushed the title into the corner).
test("island: a two-line expanded leading region fits its row", async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 164 });
  const twoLines = activity("music", {
    islandLeading: {
      type: "vstack",
      alignment: "leading",
      spacing: 0,
      children: [
        { type: "text", content: "Night Drive", fontSize: 13, fontWeight: "semibold" },
        { type: "text", content: "Synth Club", fontSize: 11 },
      ],
    },
  });
  await stub(page, { ...VIEW, flush: false, gap: 36, compact: [180, 32], activities: [twoLines] });
  await page.goto(islandUrl());
  const pill = page.locator(".isl");
  await pill.hover();
  await expect(pill).toHaveCSS("width", "400px");
  await pill.evaluate((e) => Promise.all(e.getAnimations({ subtree: true }).map((a) => a.finished)));
  const x = page.locator(".layer.x");
  const title = (await x.getByText("Night Drive").boundingBox())!;
  const sub = (await x.getByText("Synth Club").boundingBox())!;
  const slot = (await x.locator(".slot").first().boundingBox())!;
  expect(title.x).toBeGreaterThanOrEqual(12);
  // Below the corner's curve (radius 22) where the title starts.
  expect(title.y).toBeGreaterThanOrEqual(4);
  expect(sub.y).toBeGreaterThanOrEqual(title.y + title.height - 1);
  expect(sub.y + sub.height).toBeLessThanOrEqual(slot.y + slot.height);
  await page.screenshot({ path: shot("expanded-two-lines.png"), omitBackground: true });
});

// Contract v4 `env`: the island reports `env.isStale` from the request's `staleAt` and
// redraws when it passes (paused clock, no real waiting); `env.platform` / `env.family`
// come from the renderer.
// Given an activity with staleAt one minute ahead, When the paused clock passes it, Then the
// branch switches from "fresh" to "old".
test("island: env.isStale flips at staleAt, env.platform / family are the renderer's", async ({ page }) => {
  await page.clock.install({ time: 1_000_000 });
  await page.setViewportSize({ width: 400, height: 164 });
  const stale = activity("build", {
    compactTrailing: { type: "text", content: "{{env.platform}}/{{env.family}}" },
    compactLeading: {
      type: "vstack",
      children: [
        { type: "text", content: "fresh", when: { path: "env.isStale", eq: false } },
        { type: "text", content: "old", when: { path: "env.isStale" } },
      ],
    },
  });
  await stub(page, { ...VIEW, activities: [{ ...stale, request: { ...stale.request, staleAt: 1_060_000 } }] });
  await page.goto(islandUrl());
  const compact = page.locator(".layer.c");
  await expect(compact.getByText("desktop/medium")).toBeVisible();
  await expect(compact.getByText("fresh")).toBeVisible();
  await expect(compact.getByText("old")).toHaveCount(0);
  // One minute later the page redraws by itself.
  await page.clock.runFor(61_000);
  await expect(compact.getByText("old")).toBeVisible();
  await expect(compact.getByText("fresh")).toHaveCount(0);
});

// A desktop activity window (`activitySurface: "window"`) reads `staleAt` from
// `stale:activity.<id>`; a config push reads it again.
// Given a stored staleAt 30 s ahead, When the paused clock passes it, Then the window redraws
// with the stale branch.
test("activity window: env.isStale from the stored staleAt, redrawn when it passes", async ({ page }) => {
  await page.clock.install({ time: 1_000_000 });
  await page.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>;
    w.__TAURI_INTERNALS__ = {
      invoke: (cmd: string, args: Record<string, unknown> = {}) => {
        if (cmd.endsWith("get_widget_config"))
          return Promise.resolve({
            medium: {
              type: "vstack",
              children: [
                { type: "text", content: "{{env.platform}}:{{env.family}}" },
                { type: "text", content: "fresh", when: { not: { path: "env.isStale" } } },
                { type: "text", content: "old", when: { path: "env.isStale", eq: true } },
              ],
            },
          });
        if (cmd.endsWith("get_items") && args.key === "stale:activity.ride") return Promise.resolve("1030000");
        return Promise.resolve(null);
      },
      transformCallback: () => 1,
      metadata: { currentWindow: { label: "activity-ride" } },
    };
  });
  const q = new URLSearchParams({ group: "g", widgetId: "activity.ride", size: "medium" });
  await page.goto(`${pathToFileURL(WIDGET_HTML).href}?${q}`);
  await expect(page.getByText("desktop:medium")).toBeVisible();
  await expect(page.getByText("fresh")).toBeVisible();
  await expect(page.getByText("old")).toHaveCount(0);
  await page.clock.runFor(31_000);
  await expect(page.getByText("old")).toBeVisible();
  await expect(page.getByText("fresh")).toHaveCount(0);
});

/** Expanded `.isl`, its transitions finished. */
async function expand(page: Page) {
  const pill = page.locator(".isl");
  await pill.hover();
  await expect(pill).toHaveClass(/open/);
  await pill.evaluate((e) => Promise.all(e.getAnimations({ subtree: true }).map((a) => a.finished)));
  return pill;
}

// Given activities whose bottom layout is one line or a full card, When the island expands,
// Then the pill is as tall as its content (the band row, the layout, nothing empty below;
// a fixed 132 px body left half of a one-line Monitor island black) and nothing is clipped.
test("island: the expanded pill fits its content", async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 300 });
  const oneLine = activity("short", {
    layout: { type: "text", content: "One line", fontSize: 13, padding: 8 },
  });
  await stub(page, { ...VIEW, flush: false, gap: 36, compact: [180, 32], activities: [oneLine] });
  await page.goto(islandUrl());
  const pill = await expand(page);
  const pb = (await pill.boundingBox())!;
  const line = (await page.locator(".layer.x").getByText("One line").boundingBox())!;
  // Band row (44) + the padded line, within a few px; not the old 32 + 132.
  expect(pb.height).toBeLessThan(110);
  expect(pb.y + pb.height - (line.y + line.height)).toBeLessThanOrEqual(14);
  expect(line.y + line.height).toBeLessThanOrEqual(pb.y + pb.height);
  await page.screenshot({ path: shot("expanded-fit-short.png"), omitBackground: true });
});

test("island: a tall layout grows the pill and stays whole", async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 300 });
  await stub(page, { ...VIEW, flush: false, gap: 36, compact: [180, 32] });
  await page.goto(islandUrl());
  const pill = await expand(page);
  const pb = (await pill.boundingBox())!;
  const stop = (await page.locator(".layer.x").getByText("Stop").boundingBox())!;
  expect(stop.y + stop.height).toBeLessThanOrEqual(pb.y + pb.height);
  expect(pb.y + pb.height - (stop.y + stop.height)).toBeLessThanOrEqual(20);
});

// Given a leading region text wider than its slot ("macOS-27.dmg" next to a notch), When the
// island expands, Then the text is one line cut with an ellipsis inside the slot, not clipped.
test("island: a long leading text ends with an ellipsis", async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 300 });
  const long = activity("dl", {
    islandLeading: { type: "text", content: "macOS-27-installer-final.dmg", fontSize: 13, fontWeight: "semibold" },
  });
  // A 14" notch: 185 px gap leaves (400 - 185) / 2 = 107 px per side.
  await stub(page, { ...VIEW, activities: [long] });
  await page.goto(islandUrl());
  await expand(page);
  const text = page.locator(".layer.x").getByText("macOS-27-installer-final.dmg");
  const m = await text.evaluate((e) => {
    const slot = e.closest(".slot")!.getBoundingClientRect();
    const r = e.getBoundingClientRect();
    const cs = getComputedStyle(e);
    return { overflow: cs.textOverflow, nowrap: cs.whiteSpace, cut: e.scrollWidth > e.clientWidth, right: r.right, slotRight: slot.right, lines: Math.round(r.height / parseFloat(cs.lineHeight || "16")) };
  });
  expect(m.overflow).toBe("ellipsis");
  expect(m.nowrap).toBe("nowrap");
  expect(m.cut).toBe(true);
  expect(m.right).toBeLessThanOrEqual(m.slotRight);
  await page.screenshot({ path: shot("expanded-ellipsis.png"), omitBackground: true });
});
