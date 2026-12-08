import { test, expect, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { FIXTURES_ROOT, SIZE_VIEWPORTS, settledShot, widgetHtmlUrl } from "./helpers.js";
import { OUT_ROOT } from "./cases.js";

// Story: the example app's presets (shared fixtures `tests/fixtures/resolve/example-*.json`)
// drawn by the desktop renderer at the fixture's clock. Given each preset and size, When the
// window renders it, Then it draws without an error, with no unfilled `{{…}}` and no literal
// "null" / "undefined" text. Screenshots go to out/examples/ for review (not goldens: the
// presets change with the example, their contract is the resolve fixture).
const dir = path.join(FIXTURES_ROOT, "resolve");
const files = fs.readdirSync(dir).filter((f) => f.startsWith("example-")).sort();

async function open(page: Page, config: unknown, nowMs: number, size: string) {
  await page.addInitScript((now) => {
    Date.now = () => now;
  }, nowMs);
  await page.addInitScript((cfg) => {
    (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
      invoke: (cmd: string) => Promise.resolve(String(cmd).includes("get_widget_config") ? cfg : String(cmd).includes("listen") ? 1 : null),
      transformCallback: () => 1,
      metadata: { currentWindow: { label: "test" } },
    };
  }, config);
  await page.setViewportSize(SIZE_VIEWPORTS[size]);
  await page.goto(widgetHtmlUrl(size, "dark"));
  await page.waitForFunction(() => {
    const root = document.getElementById("root");
    return !!root && (!!root.querySelector(".w-err") || (!root.querySelector(".w-empty") && root.children.length > 0));
  });
}

test("every example preset has a fixture", () => expect(files.length).toBeGreaterThan(15));

// Story: a tappable card under unstyled root wrappers (root vstack -> link -> card: Quote and
// Countdown small) takes the whole canvas, as WidgetKit draws it (`passesCanvas` in
// DynamicElementView.swift), instead of ending at its content with the surface below.
for (const name of ["example-quote", "example-countdown"]) {
  test(`${name} small: the card under root wrappers fills the canvas`, async ({ page }) => {
    const fixture = JSON.parse(fs.readFileSync(path.join(dir, `${name}.json`), "utf8"));
    await open(page, fixture.config, fixture.ctx.nowMs, "small");
    const card = await page.evaluate(() => {
      // The wrapper's first child is the root element; follow single children to the card.
      let el = document.querySelector("#root > div > div > div") as HTMLElement | null;
      while (el && !el.style.background && el.children.length === 1) el = el.children[0] as HTMLElement;
      const r = el!.getBoundingClientRect();
      return { top: r.top, bottom: r.bottom, height: r.height };
    });
    expect(card).toEqual({ top: 0, bottom: SIZE_VIEWPORTS.small.height, height: SIZE_VIEWPORTS.small.height });
  });
}

for (const f of files) {
  const fixture = JSON.parse(fs.readFileSync(path.join(dir, f), "utf8"));
  for (const size of ["small", "medium", "large"]) {
    if (!fixture.config[size]) continue;
    test(`example ${f.replace(/\.json$/, "")} ${size}`, async ({ page }) => {
      await open(page, fixture.config, fixture.ctx.nowMs, size);
      expect(await page.locator(".w-err").count(), await page.locator(".w-err").allInnerTexts().then((t) => t.join())).toBe(0);
      const text = await page.locator("#root").innerText();
      expect(text).not.toMatch(/\{\{|\}\}/);
      expect(text).not.toMatch(/\b(null|undefined|NaN)\b/);
      const out = path.join(OUT_ROOT, "examples", `${f.replace(/\.json$/, "")}.${size}.png`);
      fs.mkdirSync(path.dirname(out), { recursive: true });
      fs.writeFileSync(out, await settledShot(page));
    });
  }
}
