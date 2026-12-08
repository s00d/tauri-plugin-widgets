// Story: the command inventory. Every command build.rs registers (and so the ACL permits)
// is reachable from guest-js, and each wrapper sends exactly the Rust handler's arguments in
// camelCase (Tauri renames snake_case params; a wrong key arrives as a missing argument).
// Rust side: build.rs `COMMANDS` and the `#[tauri::command]` signatures in src/commands/*.rs.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import * as api from "../../guest-js/index";

// @tauri-apps/api/mocks installs its fake IPC on `window`; the unit tests run in node.
(globalThis as { window?: unknown }).window ??= globalThis;

const root = join(__dirname, "../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");

/** Tauri's built-in mobile listener commands (`addPluginListener`): ACL entries in build.rs,
 *  served by the Kotlin `Plugin` base class, so no Rust handler and no wrapper of ours. */
const FRAMEWORK = ["register_listener", "remove_listener"];
/** build.rs `COMMANDS`, less [FRAMEWORK]. */
const COMMANDS: string[] = [...read("build.rs").match(/const COMMANDS: &\[&str\] = &\[([\s\S]*?)\];/)![1].matchAll(/"([a-z_]+)"/g)]
  .map((m) => m[1])
  .filter((c) => !FRAMEWORK.includes(c));

/** The IPC arguments of every `#[tauri::command]` in src/commands/*.rs (injected `AppHandle`
 *  / `State` params left out), as Tauri names them on the wire. */
const camel = (s: string) => s.replace(/_([a-z])/g, (_, c: string) => c.toUpperCase());
const RUST_ARGS = new Map<string, string[]>(
  [...readdirSync(join(root, "src/commands")).map((f) => read(`src/commands/${f}`)).join("\n").matchAll(/#\[tauri::command\][^]*?pub (?:async )?fn ([a-z_]+)(?:<[^>]*>)?\(([^)]*)\)/g)].map(([, name, params]) => [
    name,
    params
      .split(",")
      .map((p) => p.trim())
      .filter((p) => /^(mut\s+)?[a-z_]+\s*:/.test(p) && !/:\s*(AppHandle|State|tauri::Webview)</.test(p))
      .map((p) => camel(p.replace(/^mut\s+/, "").split(":")[0].trim()))
      .sort(),
  ]),
);

/** Commands only the built-in renderer (widget-src) calls; no public wrapper by design. */
const RENDERER_ONLY: Record<string, string> = { activity_island: "widget-src/main.ts" };
/** Commands only a listener helper sends (checked in "listener helpers subscribe first"). */
const LISTENER_ONLY: Record<string, string> = { sync_widget_lifecycle: "onWidgetLifecycle", apply_widget_tap: "onWidgetAction" };
/** Handler params only the built-in renderer sends (the widget window's tap); public wrappers leave them out. */
const RENDERER_ARGS: Record<string, string[]> = { set_widget_state: ["tap"] };

const content = { id: "a1", title: "t" } as never;
/** One call per command with every optional argument given, so the full argument set goes out. */
const CALLS: Record<string, () => Promise<unknown>> = {
  set_items: () => api.setItems("k", "v", "g"),
  get_items: () => api.getItems("k", "g"),
  set_register_widget: () => api.setRegisterWidget(["w"]),
  reload_all_timelines: () => api.reloadAllTimelines(),
  reload_timelines: () => api.reloadTimelines("w"),
  request_widget: () => api.requestWidget(),
  create_widget_window: () => api.createWidgetWindow({ label: "l", group: "g", widgetId: "w" } as never),
  close_widget_window: () => api.closeWidgetWindow("l"),
  set_widget_config: () => api.setWidgetConfig({} as never, "g", "w", true, "i"),
  set_widget_config_from_path: () => api.setWidgetConfigFromPath("/p.json", "g", "w", true, "i"),
  get_widget_config: () => api.getWidgetConfig("g", "w", "i"),
  widget_action: () => api.widgetAction("a", "p", { widgetId: "w", group: "g" }),
  poll_pending_actions: () => api.pollPendingWidgetActions("g", ["state"]),
  report_receipt: () => api.reportReceipt({ group: "g" } as never),
  get_widget_diagnostics: () => api.getWidgetDiagnostics("g"),
  get_widget_trace: () => api.getWidgetTrace("g", { since: 1 }),
  flush_widget_trace: () => api.flushWidgetTrace(),
  set_widget_data: () => api.setWidgetData("w", { a: 1 }, { instance: "i", group: "g", skipReload: true }),
  set_widget_instances: () => api.setWidgetInstances("w", [], "g"),
  get_active_widgets: () => api.getActiveWidgets("g"),
  start_activity: () => api.startActivity(content, "g"),
  update_activity: () => api.updateActivity(content, "g"),
  end_activity: () => api.endActivity("a1", 10, { content, dismissalPolicy: "default", group: "g" }),
  list_activities: () => api.listActivities(),
  get_activity_push_to_start_token: () => api.getActivityPushToStartToken(),
  get_activity_push_token: () => api.getActivityPushToken("a1"),
  set_widget_state: () => api.setWidgetState("w", { on: "$toggle" }, { instance: "i", group: "g", skipReload: true }),
  get_widget_state: () => api.getWidgetState("w", { instance: "i", group: "g" }),
  register_activity_template: () => api.registerActivityTemplate("t", {}, "g"),
  get_widget_push_token: () => api.getWidgetPushToken("g"),
  can_promote_activities: () => api.canPromoteActivities(),
  open_activity_promotion_settings: () => api.openActivityPromotionSettings(),
  check_activity_permission: () => api.checkActivityPermission(),
  request_activity_permission: () => api.requestActivityPermission(),
  preload_images: () => api.preloadImages([{ key: "k", data: "AAAA" }], "g", { skipReload: true }),
  clear_images: () => api.clearImages(["k"], "g", { skipReload: true }),
  set_widget_secret: () => api.setWidgetSecret("n", "test-value", "g"),
  delete_widget_secret: () => api.deleteWidgetSecret("n", "g"),
  refresh_widget_source: () => api.refreshWidgetSource("w", { instance: "i", group: "g" }),
  set_controls: () => api.setControls([{ id: "c", kind: "button", title: "t", systemName: "s" }], "g"),
  get_controls: () => api.getControls("g"),
  reload_controls: () => api.reloadControls(["c"]),
  get_active_controls: () => api.getActiveControls(),
  request_add_control: () => api.requestAddControl("c"),
  get_control_push_tokens: () => api.getControlPushTokens(),
  set_quick_actions: () => api.setQuickActions([{ id: "q", title: "Q" }]),
  get_quick_actions: () => api.getQuickActions(),
  pin_quick_action: () => api.pinQuickAction("q"),
  get_watch_status: () => api.getWatchStatus(),
};

type Sent = { cmd: string; args: Record<string, unknown> };
function record(): Sent[] {
  const sent: Sent[] = [];
  mockIPC((cmd, args) => {
    sent.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
    return cmd.endsWith("|poll_pending_actions") || cmd.endsWith("|list_activities") ? [] : true;
  });
  return sent;
}

afterEach(() => clearMocks());

describe("command inventory: build.rs COMMANDS ↔ guest-js wrappers ↔ Rust handlers", () => {
  // Given build.rs and src/commands.rs, When the command lists are read, Then every registered
  // command has a handler and is either wrapped in guest-js or called by the built-in renderer.
  it("every registered command has a handler and exactly one caller kind", () => {
    expect(COMMANDS.length).toBeGreaterThanOrEqual(31);
    expect([...RUST_ARGS.keys()].sort()).toStrictEqual([...COMMANDS].sort());
    for (const c of COMMANDS) expect([CALLS, RENDERER_ONLY, LISTENER_ONLY].filter((m) => c in m).length, c).toBe(1);
    expect(Object.keys(CALLS).filter((c) => !COMMANDS.includes(c))).toStrictEqual([]);
  });

  // Given a mocked IPC, When each wrapper is called with every option, Then exactly one invoke
  // goes to `plugin:widgets|<command>` and its argument keys are the handler's, in camelCase.
  for (const [command, call] of Object.entries(CALLS)) {
    it(`${command}: one invoke, camelCase args equal to the Rust params`, async () => {
      const sent = record();
      await call();
      expect(sent.map((s) => s.cmd)).toStrictEqual([`plugin:widgets|${command}`]);
      const keys = Object.keys(sent[0].args).sort();
      expect(keys.filter((k) => k.includes("_")), "snake_case key on the wire").toStrictEqual([]);
      expect(keys).toStrictEqual(RUST_ARGS.get(command)!.filter((p) => !RENDERER_ARGS[command]?.includes(p)));
    });
  }

  // Given the renderer-only commands, When their caller's source is read, Then it invokes them
  // with camelCase keys that the handler takes.
  it("renderer-only commands are invoked by the renderer with handler params", () => {
    for (const [command, file] of Object.entries(RENDERER_ONLY)) {
      const src = read(file);
      expect(src).toContain(`"plugin:widgets|${command}"`);
      for (const p of RUST_ARGS.get(command)!) expect(src, `${file} sends ${p}`).toMatch(new RegExp(`ask\\(\\{ ${p}`));
    }
    for (const [command, params] of Object.entries(RENDERER_ARGS)) {
      for (const p of params) {
        expect(RUST_ARGS.get(command), `${command} takes ${p}`).toContain(p);
        expect(read("widget-src/main.ts"), `the renderer sends ${p}`).toMatch(new RegExp(`\\b${p}: \\{`));
      }
    }
  });

  // Given the listener helpers, When they start, Then each subscribes before it asks for what
  // may already be waiting (ADR 0011 I5 / I6): `onWidgetStateChange` listens, then opens the
  // `state` stream with one poll; `onActivityTokens` registers its native listeners, then
  // reports the tokens iOS already issued through the getters.
  it("listener helpers subscribe first, then fetch what is already there", async () => {
    const sent: Sent[] = [];
    mockIPC((cmd, args) => {
      sent.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
      if (cmd.endsWith("|list_activities")) return ["a1", "a2"];
      if (cmd.endsWith("|get_activity_push_token")) return (args as { id: string }).id === "a1" ? "aa01" : null;
      if (cmd.endsWith("|get_activity_push_to_start_token")) return "ff00";
      return cmd.endsWith("|poll_pending_actions") ? [] : 1;
    });
    await api.onWidgetStateChange(() => {}, "g");
    expect(sent.map((s) => s.cmd)).toStrictEqual(["plugin:event|listen", "plugin:widgets|poll_pending_actions"]);
    expect(sent[0].args.event).toBe("widget-state-changed");
    expect(sent[1].args).toStrictEqual({ group: "g", streams: ["state"] });

    // `onWidgetLifecycle`: listen, register the Android wake, then count itself as a listener
    // and sync; unlisten uncounts it. Arguments are the handler's (camelCase).
    sent.length = 0;
    const stop = await api.onWidgetLifecycle(() => {}, "g");
    expect(sent.map((s) => s.cmd)).toStrictEqual([
      "plugin:event|listen",
      "plugin:widgets|register_listener",
      "plugin:widgets|sync_widget_lifecycle",
    ]);
    expect(sent[0].args.event).toBe("widget-lifecycle");
    expect(sent[1].args.event).toBe("widget-lifecycle-pending");
    expect(sent[2].args).toStrictEqual({ group: "g", listener: "add" });
    expect(Object.keys(sent[2].args).sort()).toStrictEqual(RUST_ARGS.get("sync_widget_lifecycle"));
    sent.length = 0;
    stop();
    await new Promise((r) => setTimeout(r, 0));
    expect(sent.at(-1)).toStrictEqual({ cmd: "plugin:widgets|sync_widget_lifecycle", args: { group: "g", listener: "remove" } });

    sent.length = 0;
    const got: unknown[] = [];
    await api.onActivityTokens((e) => got.push(e));
    const cmds = sent.map((s) => s.cmd);
    const firstGetter = cmds.indexOf("plugin:widgets|list_activities");
    expect(firstGetter).toBeGreaterThan(0);
    expect(cmds.slice(0, firstGetter).every((c) => c.includes("register"))).toBe(true);
    expect(got).toStrictEqual([
      { kind: "activity", id: "a1", pushToken: "aa01" },
      { kind: "pushToStart", pushToStartToken: "ff00" },
    ]);
  });

  // Given no group (the example app relies on plugins.widgets.appGroup), When a built-in
  // widget window opens, Then the call reaches the host, which resolves the default group.
  it("createWidgetWindow leaves a missing group to the host's appGroup", async () => {
    const sent = record();
    await api.createWidgetWindow({ label: "l", widgetId: "w", group: undefined });
    expect(sent.map((s) => s.cmd)).toStrictEqual(["plugin:widgets|create_widget_window"]);
  });

  // Given a wrapper's guard, When a required argument is empty, Then it throws before any IPC.
  it("empty required arguments never reach the IPC", async () => {
    const sent = record();
    await expect(api.setItems("", "v")).rejects.toThrow(/key/);
    await expect(api.setWidgetConfig({} as never, "g", "")).rejects.toThrow(/widgetId/);
    await expect(api.setWidgetConfigFromPath("  ")).rejects.toThrow(/path/);
    await expect(api.closeWidgetWindow("")).rejects.toThrow(/label/);
    await expect(api.createWidgetWindow({ label: "l" } as never)).rejects.toThrow(/widgetId/);
    await expect(api.registerActivityTemplate("", {})).rejects.toThrow(/name/);
    await expect(api.setWidgetSecret("", "v")).rejects.toThrow(/name/);
    await expect(api.refreshWidgetSource("")).rejects.toThrow(/widgetId/);
    expect(sent).toStrictEqual([]);
  });
});
