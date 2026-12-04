import { test, expect } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import {
  SIZE_VIEWPORTS,
  UPDATE_SNAPSHOTS,
  assertNoLiteralNullText,
  collectTexts,
  dumpTree,
  eventPixelPath,
  hideChrome,
  installActionMap,
  listEventScenarios,
  normalizeTree,
  stubTauriSimple,
  waitForRender,
  widgetHtmlUrl,
} from "./event-helpers.js";

const scenarios = listEventScenarios();

// Stories, one per scenario file: Given the `before` config rendered, When the scenario's
// element is clicked and its action pushes the `after` config, Then the texts change as listed.
for (const sc of scenarios) {
  test(`event ${sc.id} [${sc.size}]`, async ({ page }) => {
    const vp = SIZE_VIEWPORTS[sc.size] ?? SIZE_VIEWPORTS.small;
    await page.setViewportSize(vp);
    await stubTauriSimple(page, sc.before);
    await page.goto(widgetHtmlUrl(sc.size));
    await waitForRender(page);
    await installActionMap(page, { [sc.action]: sc.after });
    await hideChrome(page);

    const beforeTree = normalizeTree(await dumpTree(page));
    expect(beforeTree).not.toBeNull();
    assertNoLiteralNullText(beforeTree!);
    const beforeTexts = collectTexts(beforeTree!);
    for (const t of sc.assertBeforeTexts) {
      expect(beforeTexts, `before missing "${t}"`).toContain(t);
    }

    const beforePng = eventPixelPath(sc.id, "before");
    if (UPDATE_SNAPSHOTS) {
      fs.mkdirSync(path.dirname(beforePng), { recursive: true });
      await page.locator("#root").screenshot({ path: beforePng, omitBackground: true });
    }

    // Prefer click by visible text; fall back to action attribute scan via evaluate.
    const clicked = await page.evaluate((clickText) => {
      const root = document.getElementById("root");
      if (!root) return false;
      const all = [...root.querySelectorAll("*")];
      const el = all.find((n) => (n.textContent || "").trim() === clickText);
      if (el && el instanceof HTMLElement) {
        el.click();
        return true;
      }
      return false;
    }, sc.clickText);
    expect(clicked, `click target "${sc.clickText}"`).toBe(true);

    // Wait for re-render after config push
    await page.waitForFunction(
      (afterNeedle) => {
        const root = document.getElementById("root");
        if (!root) return false;
        const txt = root.innerText || "";
        return afterNeedle.every((t: string) => txt.includes(t));
      },
      sc.assertAfterTexts,
    );

    const afterTree = normalizeTree(await dumpTree(page));
    expect(afterTree).not.toBeNull();
    assertNoLiteralNullText(afterTree!);
    const afterTexts = collectTexts(afterTree!);
    for (const t of sc.assertAfterTexts) {
      expect(afterTexts, `after missing "${t}"`).toContain(t);
    }
    for (const t of sc.assertGoneAfter ?? []) {
      expect(afterTexts, `after still has "${t}"`).not.toContain(t);
    }

    const actions = await page.evaluate(
      () => (window as unknown as { __ACTIONS__: Array<{ action: string }> }).__ACTIONS__,
    );
    expect(actions.map((a) => a.action)).toContain(sc.action);

    const afterPng = eventPixelPath(sc.id, "after");
    if (UPDATE_SNAPSHOTS) {
      fs.mkdirSync(path.dirname(afterPng), { recursive: true });
      await page.locator("#root").screenshot({ path: afterPng, omitBackground: true });
    } else if (fs.existsSync(beforePng) && fs.existsSync(afterPng)) {
      // Soft invariant: before/after screenshots differ when action mutates UI.
      const b = fs.readFileSync(beforePng);
      const a = fs.readFileSync(afterPng);
      expect(Buffer.compare(b, a) !== 0, "before/after PNG identical").toBe(true);
    }
  });
}

/** Host stub for the S8 story: listeners by event name, a store, `get_widget_config` replies
 *  that can be held, and every receipt (one per render) awaitable — no sleeps, no polling. */
async function stubHost(page: import("@playwright/test").Page, initial: unknown) {
  await page.addInitScript((cfg) => {
    type Cb = (e: { payload: unknown }) => void;
    const callbacks: Record<number, Cb> = {};
    const listeners: Record<string, Cb> = {};
    const held: Array<() => void> = [];
    let hold = false;
    let onHeld: (() => void) | null = null;
    let receipts = 0;
    const waiters: Array<{ n: number; done: () => void }> = [];
    const w = window as unknown as Record<string, unknown>;
    const store = { config: cfg as unknown };
    w.__HOST__ = {
      store,
      emit: (event: string, payload: unknown) => listeners[event]({ payload }),
      /** The next `get_widget_config` reads the store now and answers on `release()`. */
      holdNextConfigRead: () => {
        hold = true;
        return new Promise<void>((r) => (onHeld = r));
      },
      release: () => held.shift()!(),
      receipts: (n: number) =>
        new Promise<void>((r) => (receipts >= n ? r() : waiters.push({ n, done: r }))),
    };
    w.__TAURI_INTERNALS__ = {
      invoke: (cmd: string, args: Record<string, unknown> = {}) => {
        if (cmd === "plugin:event|listen") {
          listeners[String(args.event)] = callbacks[Number(args.handler)];
          return Promise.resolve(args.handler);
        }
        if (cmd === "plugin:widgets|get_widget_config") {
          const snapshot = store.config;
          if (!hold) return Promise.resolve(snapshot);
          hold = false;
          return new Promise((res) => {
            held.push(() => res(snapshot));
            onHeld?.();
          });
        }
        if (cmd === "plugin:widgets|report_receipt") {
          receipts++;
          for (const x of waiters.splice(0)) {
            if (receipts >= x.n) x.done();
            else waiters.push(x);
          }
        }
        return Promise.resolve(null);
      },
      transformCallback: (f: Cb) => {
        const id = Object.keys(callbacks).length + 1;
        callbacks[id] = f;
        return id;
      },
      metadata: { currentWindow: { label: "test" } },
    };
  }, initial);
}

const textConfig = (s: string) => ({ version: 1, small: { type: "text", content: s } });

/**
 * S8 / ADR 0011 I7: a reload that started before a config push must not undo the push.
 * Given the window shows config A,
 * When a reload's `get_widget_config` reads A and its reply is held,
 *  and the host writes B and pushes B (the window shows B),
 *  and the held reply A then arrives,
 * Then the window still shows B, and the next reload reads B from the store.
 */
test("config push wins over a reload that started before it (A, B, B, A)", async ({ page }) => {
  await page.setViewportSize(SIZE_VIEWPORTS.small);
  await stubHost(page, textConfig("Alpha"));
  await page.goto(widgetHtmlUrl("small"));
  const root = page.locator("#root");
  type Host = {
    store: { config: unknown };
    emit: (e: string, p: unknown) => void;
    holdNextConfigRead: () => Promise<void>;
    release: () => void;
    receipts: (n: number) => Promise<void>;
  };

  await page.evaluate(() => (window as unknown as { __HOST__: Host }).__HOST__.receipts(1));
  expect(await root.innerText()).toContain("Alpha");

  await page.evaluate(() => {
    const h = (window as unknown as { __HOST__: Host }).__HOST__;
    const held = h.holdNextConfigRead();
    h.emit("widget-update", null);
    return held;
  });

  await page.evaluate(
    ({ b }) => {
      const h = (window as unknown as { __HOST__: Host }).__HOST__;
      h.store.config = b;
      h.emit("widget-config-push", { config: b, widgetId: "w", group: "g" });
      return h.receipts(2);
    },
    { b: textConfig("Bravo") },
  );
  expect(await root.innerText()).toContain("Bravo");

  await page.evaluate(() => {
    const h = (window as unknown as { __HOST__: Host }).__HOST__;
    h.release();
    return h.receipts(3);
  });
  expect(await root.innerText()).toContain("Bravo");
  expect(await root.innerText()).not.toContain("Alpha");

  await page.evaluate(() => {
    const h = (window as unknown as { __HOST__: Host }).__HOST__;
    h.emit("widget-update", null);
    return h.receipts(4);
  });
  expect(await root.innerText()).toContain("Bravo");
});

test("event corpus non-empty", () => {
  expect(scenarios.length, "add fixtures under tests/fixtures/events/").toBeGreaterThan(0);
});
