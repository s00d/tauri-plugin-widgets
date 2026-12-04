// Story: the command inventory. Every command build.rs registers (and so the ACL permits)
// is reachable from guest-js, and each wrapper sends exactly the Rust handler's arguments in
// camelCase (Tauri renames snake_case params; a wrong key arrives as a missing argument).
// Rust side: build.rs `COMMANDS` and the `#[tauri::command]` signatures in src/commands.rs.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import * as api from "../../guest-js/index";

// @tauri-apps/api/mocks installs its fake IPC on `window`; the unit tests run in node.
(globalThis as { window?: unknown }).window ??= globalThis;

const root = join(__dirname, "../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");

/** build.rs `COMMANDS`. */
const COMMANDS: string[] = [...read("build.rs").match(/const COMMANDS: &\[&str\] = &\[([\s\S]*?)\];/)![1].matchAll(/"([a-z_]+)"/g)].map((m) => m[1]);

/** The IPC arguments of every `#[tauri::command]` in src/commands.rs (injected `AppHandle`
 *  / `State` params left out), as Tauri names them on the wire. */
const camel = (s: string) => s.replace(/_([a-z])/g, (_, c: string) => c.toUpperCase());
const RUST_ARGS = new Map<string, string[]>(
  [...read("src/commands.rs").matchAll(/#\[tauri::command\][^]*?pub (?:async )?fn ([a-z_]+)(?:<[^>]*>)?\(([^)]*)\)/g)].map(([, name, params]) => [
    name,
    params
      .split(",")
      .map((p) => p.trim())
      .filter((p) => /^(mut\s+)?[a-z_]+\s*:/.test(p) && !/:\s*(AppHandle|State)</.test(p))
      .map((p) => camel(p.replace(/^mut\s+/, "").split(":")[0].trim()))
      .sort(),
  ]),
);

/** Commands only the built-in renderer (widget-src) calls; no public wrapper by design. */
const RENDERER_ONLY: Record<string, string> = { activity_island: "widget-src/main.ts" };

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
  poll_pending_actions: () => api.pollPendingWidgetActions("g"),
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
  set_widget_state: () => api.setWidgetState("w", { on: "$toggle" }, { instance: "i", group: "g", skipReload: true }),
  get_widget_state: () => api.getWidgetState("w", { instance: "i", group: "g" }),
  register_activity_template: () => api.registerActivityTemplate("t", {}, "g"),
  get_widget_push_token: () => api.getWidgetPushToken("g"),
  can_promote_activities: () => api.canPromoteActivities(),
  open_activity_promotion_settings: () => api.openActivityPromotionSettings(),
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
    for (const c of COMMANDS) expect(c in CALLS !== c in RENDERER_ONLY, c).toBe(true);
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
      expect(keys).toStrictEqual(RUST_ARGS.get(command));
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
  });

  // Given a wrapper's guard, When a required argument is empty, Then it throws before any IPC.
  it("empty required arguments never reach the IPC", async () => {
    const sent = record();
    await expect(api.setItems("", "v")).rejects.toThrow(/key/);
    await expect(api.setWidgetConfig({} as never, "g", "")).rejects.toThrow(/widgetId/);
    await expect(api.setWidgetConfigFromPath("  ")).rejects.toThrow(/path/);
    await expect(api.closeWidgetWindow("")).rejects.toThrow(/label/);
    await expect(api.createWidgetWindow({ label: "l" } as never)).rejects.toThrow(/group/);
    await expect(api.registerActivityTemplate("", {})).rejects.toThrow(/name/);
    expect(sent).toStrictEqual([]);
  });
});
