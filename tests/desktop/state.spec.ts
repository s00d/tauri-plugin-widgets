import { test, expect, type Page } from "@playwright/test";
import { waitForRender, widgetHtmlUrl } from "./event-helpers.js";

// Stories: `set` taps in a desktop window and the app's `setWidgetState` share one store.
// The stub keeps the store (`state:{id}` / `state:{id}#{instance}`, `null` removes a key)
// and sends `widget-state-changed` to the page's listeners, as the host does.

const config = {
  state: { v: "0" },
  small: {
    type: "vstack",
    children: [
      { type: "text", content: "v={{state.v}}" },
      { type: "button", label: "seven", set: { v: "7" } },
    ],
  },
};

async function open(page: Page, instance: string, seed: Record<string, Record<string, unknown>> = {}) {
  await page.addInitScript(([cfg, seeded]) => {
    const store: Record<string, Record<string, unknown>> = { ...seeded };
    const callbacks: Record<number, (e: unknown) => void> = {};
    const listeners: Array<{ event: string; handler: number }> = [];
    let next = 1;
    const setState = (args: { widgetId: string; instance: string | null; patch: Record<string, unknown> }) => {
      const key = "state:" + args.widgetId + (args.instance ? "#" + args.instance : "");
      const layer = { ...(store[key] ?? {}) };
      for (const [k, v] of Object.entries(args.patch)) {
        if (v === null) delete layer[k];
        else layer[k] = v;
      }
      store[key] = layer;
      const payload = { widgetId: args.widgetId, instance: args.instance, group: "g" };
      for (const l of listeners)
        if (l.event === "widget-state-changed") callbacks[l.handler]?.({ event: l.event, id: 0, payload });
      return null;
    };
    const win = window as unknown as Record<string, unknown>;
    win.__STORE__ = store;
    /** The app: `setWidgetState(widgetId, patch, { instance })`. */
    win.__APP_SET__ = (patch: Record<string, unknown>, instance: string | null) =>
      setState({ widgetId: "w", instance, patch });
    win.__TAURI_INTERNALS__ = {
      invoke: (cmd: string, args: Record<string, unknown> = {}) => {
        if (cmd.endsWith("|get_widget_config")) return Promise.resolve(cfg);
        if (cmd.endsWith("|get_items")) {
          const v = store[String(args.key)];
          return Promise.resolve(v ? JSON.stringify(v) : null);
        }
        if (cmd.endsWith("|set_widget_state"))
          return Promise.resolve(setState(args as Parameters<typeof setState>[0]));
        if (cmd === "plugin:event|listen") {
          listeners.push({ event: String(args.event), handler: Number(args.handler) });
          return Promise.resolve(listeners.length);
        }
        return Promise.resolve(null);
      },
      transformCallback: (f: (e: unknown) => void) => {
        const id = next++;
        callbacks[id] = f;
        return id;
      },
      metadata: { currentWindow: { label: "desk" } },
    };
  }, [config, seed] as const);
  await page.goto(widgetHtmlUrl("small") + "&instance=" + encodeURIComponent(instance));
  await waitForRender(page);
}

const shown = (page: Page) => page.locator("#root").getByText(/^v=/);

async function tapSeven(page: Page) {
  await page.locator("#root").getByText("seven", { exact: true }).click();
  await expect(shown(page)).toHaveText("v=7");
}

// Given a window opened without an instance (the host names its placement after the label),
// When a `set` tap writes v=7 and the app answers with `setWidgetState("w", { v: null })`,
// Then the window shows the default again: its taps write the widget's state, which the
// app's write reaches (they used to go to `state:w#desk`, which outranked every app write,
// so the Calculator kept "78" after the app's ± and %).
test("a window without an instance shares the widget's state with the app", async ({ page }) => {
  await open(page, "desk");
  await tapSeven(page);
  await page.evaluate(() => (window as unknown as { __APP_SET__: Function }).__APP_SET__({ v: null }, null));
  await expect(shown(page)).toHaveText("v=0");
});

// Given a store holding `state:w#desk` (written by a window of an older version, which
// put its taps there; no action carries that id, so the app cannot reach it),
// When the window `desk` opens without an instance,
// Then it shows the widget's state, not that leftover.
test("a window without an instance ignores state under its label", async ({ page }) => {
  await open(page, "desk", { "state:w#desk": { v: "9" } });
  await expect(shown(page)).toHaveText("v=0");
});

// Given a window opened with its own instance `B1`,
// When a `set` tap writes v=7 and the app writes the widget-wide v=1,
// Then the placement's own value still wins (per-placement state, as on the native widgets);
// When the app writes to the tap's instance,
// Then the window shows it.
test("a window with an instance keeps its own state over the widget's", async ({ page }) => {
  await open(page, "B1");
  await tapSeven(page);
  const app = (patch: Record<string, unknown>, instance: string | null) =>
    page.evaluate(([p, i]) => (window as unknown as { __APP_SET__: Function }).__APP_SET__(p, i), [patch, instance] as const);
  await app({ v: "1" }, null);
  await expect(shown(page)).toHaveText("v=7");
  await app({ v: "2" }, "B1");
  await expect(shown(page)).toHaveText("v=2");
});
