// Story: the options form of every formerly positional API function (ADR 0012 structure #13)
// sends exactly what its deprecated positional form sends, on a mocked IPC; and
// `widgetErrorKind` reads the stable kind of a rejected call.
import { afterEach, describe, expect, it, vi } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import * as api from "../../guest-js/index";

(globalThis as { window?: unknown }).window ??= globalThis;

afterEach(() => clearMocks());

/** The plugin commands `run` invokes, with their arguments (native listener registrations
 *  carry a random channel id: only their event names are kept). */
async function sent(run: () => Promise<unknown>): Promise<Array<[string, unknown]>> {
  const calls: Array<[string, unknown]> = [];
  mockIPC(
    (cmd, args) => {
      if (cmd.endsWith("_listener")) calls.push([cmd, (args as { event?: string }).event]);
      else if (cmd.startsWith("plugin:widgets|")) calls.push([cmd, args]);
      if (cmd.endsWith("|poll_pending_actions")) return [];
      if (cmd.endsWith("|get_widget_trace")) return { entries: [] };
      return null;
    },
    { shouldMockEvents: true },
  );
  const out = await run();
  if (typeof out === "function") (out as () => void)();
  clearMocks();
  return calls;
}

const config = { small: { type: "text", content: "hi" } } as api.WidgetConfig;
const content = { id: "ride", title: "Ride" };
const control = [{ id: "c", kind: "button", title: "C" }] as unknown as api.ControlConfig[];
const images = [{ key: "logo", url: "https://example.com/l.png" }];

// Given each converted function, When it is called with an options object and with the old
// positional arguments meaning the same, Then the plugin receives identical IPC calls.
const pairs: Array<[string, () => Promise<unknown>, () => Promise<unknown>]> = [
  [
    "setWidgetConfig",
    () => api.setWidgetConfig(config, { group: "g", widgetId: "w", skipReload: true, instance: "i" }),
    () => api.setWidgetConfig(config, "g", "w", true, "i"),
  ],
  ["setWidgetConfig defaults", () => api.setWidgetConfig(config, {}), () => api.setWidgetConfig(config)],
  [
    "setWidgetConfigFromPath",
    () => api.setWidgetConfigFromPath(" /w.json ", { group: "g", widgetId: "w", skipReload: true, instance: "i" }),
    () => api.setWidgetConfigFromPath(" /w.json ", "g", "w", true, "i"),
  ],
  [
    "getWidgetConfig",
    () => api.getWidgetConfig({ group: "g", widgetId: "w", instance: "i" }),
    () => api.getWidgetConfig("g", "w", "i"),
  ],
  ["getWidgetConfig defaults", () => api.getWidgetConfig({}), () => api.getWidgetConfig()],
  ["setItems", () => api.setItems("k", "v", { group: "g" }), () => api.setItems("k", "v", "g")],
  ["getItems", () => api.getItems("k", { group: "g" }), () => api.getItems("k", "g")],
  [
    "startWidgetUpdater",
    () => api.startWidgetUpdater(() => config, { group: "g", widgetId: "w", intervalMs: 0, reload: true }),
    () => api.startWidgetUpdater(() => config, "g", "w", { intervalMs: 0, reload: true }),
  ],
  ["startActivity", () => api.startActivity(content, { group: "g" }), () => api.startActivity(content, "g")],
  ["updateActivity", () => api.updateActivity(content, { group: "g" }), () => api.updateActivity(content, "g")],
  [
    "registerActivityTemplate",
    () => api.registerActivityTemplate("ride", { title: "{{data.t}}" }, { group: "g" }),
    () => api.registerActivityTemplate("ride", { title: "{{data.t}}" }, "g"),
  ],
  [
    "setWidgetInstances",
    () => api.setWidgetInstances("w", [{ id: "a", title: "A" }], { group: "g" }),
    () => api.setWidgetInstances("w", [{ id: "a", title: "A" }], "g"),
  ],
  ["setWidgetSecret", () => api.setWidgetSecret("tok", "v", { group: "g" }), () => api.setWidgetSecret("tok", "v", "g")],
  ["deleteWidgetSecret", () => api.deleteWidgetSecret("tok", { group: "g" }), () => api.deleteWidgetSecret("tok", "g")],
  ["setControls", () => api.setControls(control, { group: "g" }), () => api.setControls(control, "g")],
  ["getControls", () => api.getControls({ group: "g" }), () => api.getControls("g")],
  ["onWidgetLifecycle", () => api.onWidgetLifecycle(() => {}, { group: "g" }), () => api.onWidgetLifecycle(() => {}, "g")],
  [
    "onWidgetStateChange",
    () => api.onWidgetStateChange(() => {}, { group: "g" }),
    () => api.onWidgetStateChange(() => {}, "g"),
  ],
  [
    "pollPendingWidgetActions",
    () => api.pollPendingWidgetActions({ group: "g", streams: ["state"] }),
    () => api.pollPendingWidgetActions("g", ["state"]),
  ],
  [
    "endActivity",
    () => api.endActivity("ride", { dismissAfterMs: 5, dismissalPolicy: "immediate", group: "g" }),
    () => api.endActivity("ride", 5, { dismissalPolicy: "immediate", group: "g" }),
  ],
  [
    "preloadImages",
    () => api.preloadImages(images, { group: "g", skipReload: true }),
    () => api.preloadImages(images, "g", { skipReload: true }),
  ],
  [
    "clearImages",
    () => api.clearImages(["logo"], { group: "g", skipReload: true }),
    () => api.clearImages(["logo"], "g", { skipReload: true }),
  ],
  ["getWidgetTrace", () => api.getWidgetTrace({ group: "g", since: 7 }), () => api.getWidgetTrace("g", { since: 7 })],
];

describe("options form = deprecated positional form", () => {
  it.each(pairs)("%s", async (_name, options, positional) => {
    const viaOptions = await sent(options);
    expect(viaOptions.length).toBeGreaterThan(0);
    expect(viaOptions).toStrictEqual(await sent(positional));
  });

  it("still rejects an empty widgetId in both forms", async () => {
    mockIPC(() => null);
    await expect(api.setWidgetConfig(config, { widgetId: "" })).rejects.toThrow("'widgetId' must not be empty");
    await expect(api.setWidgetConfig(config, undefined, "")).rejects.toThrow("'widgetId' must not be empty");
  });
});

// Given an app with no explicit group (the plugin's configured appGroup is the default, as for
// setWidgetConfig), When it opens a built-in renderer window without `group`, Then the call
// reaches the plugin, which picks the default group (the example's "Open desktop widget").
describe("createWidgetWindow", () => {
  it("leaves the group to the plugin's default", async () => {
    const calls = await sent(() =>
      api.createWidgetWindow({ label: "w", width: 100, height: 100, widgetId: "example", size: "small" }),
    );
    expect(calls.map(([cmd]) => cmd)).toEqual(["plugin:widgets|create_widget_window"]);
  });
});

// Given an Android tap queued with its placement (`instance`, the scope its `set` wrote),
// When the app drains the queue, Then the action keeps `instance` so the app can answer
// into that scope (`setWidgetState(…, { instance })`).
describe("pollPendingWidgetActions", () => {
  it("keeps the tap's instance", async () => {
    mockIPC((cmd) =>
      cmd.endsWith("|poll_pending_actions")
        ? [{ action: "calc:=", ts: 1, widgetId: "example", group: "g", instance: "4" }, { action: "x", ts: 2 }]
        : null,
    );
    const got = await api.pollPendingWidgetActions({ group: "g" });
    expect(got).toEqual([
      { action: "calc:=", ts: 1, widgetId: "example", group: "g", instance: "4" },
      { action: "x", ts: 2 },
    ]);
  });
});

// Given a live updater whose builder returns the same config on most ticks (a clock whose
// text changes once a minute, ticking every 100 ms), When the interval fires, Then only a
// changed config reaches the plugin: an identical one is not re-sent (on Android each
// re-send is a ~100 KB store round trip that slowed live-activity updates).
describe("startWidgetUpdater", () => {
  it("sends a config only when it changed", async () => {
    vi.useFakeTimers();
    try {
      let sets = 0;
      mockIPC((cmd) => {
        if (cmd === "plugin:widgets|set_widget_config") sets++;
        return null;
      });
      let text = "a";
      const stop = await api.startWidgetUpdater(
        () => ({ small: { type: "text", content: text } }) as api.WidgetConfig,
        { widgetId: "w", intervalMs: 100 },
      );
      await vi.advanceTimersByTimeAsync(350);
      expect(sets).toBe(1);
      text = "b";
      await vi.advanceTimersByTimeAsync(100);
      expect(sets).toBe(2);
      stop();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("widgetErrorKind", () => {
  // Given rejections as the plugin sends them (a string) or as an Error, When the kind is
  // read, Then a known "<Kind>: " prefix is that kind, any other message is "Error", and a
  // value that is no error at all is null.
  it("reads the stable kind prefix", async () => {
    mockIPC(() => {
      throw "Unsupported: `requestAddControl` is not supported on this platform";
    });
    const rejected = await api.requestAddControl("c").catch((e: unknown) => e);
    expect(api.widgetErrorKind(rejected)).toBe("Unsupported");
    expect(api.widgetErrorKind("Invalid: bad id")).toBe("Invalid");
    expect(api.widgetErrorKind(new Error("UnknownControl: x"))).toBe("UnknownControl");
    expect(api.widgetErrorKind("ControlShapeChanged: y")).toBe("ControlShapeChanged");
    expect(api.widgetErrorKind("IO error: denied")).toBe("Error");
    expect(api.widgetErrorKind("Unsupported")).toBe("Error");
    expect(api.widgetErrorKind(42)).toBeNull();
    expect(api.widgetErrorKind(undefined)).toBeNull();
  });
});
