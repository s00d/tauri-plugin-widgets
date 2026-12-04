// Device preview through the app's dev server (ADR 0008 §8): `liveWidgets` applies a
// module's configs and activities on load and on every accepted HMR update; a disposed
// module version sends nothing more. The bundler is a fake hot context; IPC is recorded.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { liveWidgets, type HotContext, type LiveSet } from "../../guest-js/dev";

const calls: { cmd: string; args: Record<string, unknown> }[] = [];
/** While set, `invoke` waits for it: a call the test holds in flight. */
let gate: Promise<void> | null = null;
/** Called after each recorded call (an event, not polling). */
let onCall: (() => void) | null = null;
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd: cmd.replace("plugin:widgets|", ""), args });
    onCall?.();
    if (gate) await gate;
    if (args.widgetId === "broken") throw new Error("invalid config");
    return cmd.endsWith("start_activity") ? { id: "x", surface: "desktop" } : { reload: { outcome: "reloaded" } };
  },
  addPluginListener: async () => ({ unregister() {} }),
}));
beforeEach(() => {
  calls.length = 0;
  gate = null;
  onCall = null;
});

/** One module's `import.meta.hot`, kept across its versions, as Vite does. */
class FakeHot implements HotContext {
  private accepted = false;
  private disposers: ((data: unknown) => void)[] = [];
  accept(): void {
    this.accepted = true;
  }
  dispose(cb: (data: unknown) => void): void {
    this.disposers.push(cb);
  }
  /** The module was edited: dispose the old version, run the new one. A module that did
   *  not accept its update is a full page reload, not an HMR update. */
  update(runNewVersion: () => Promise<void>): Promise<void> {
    if (!this.accepted) throw new Error("not accepted: full reload");
    const disposers = this.disposers;
    this.disposers = [];
    this.accepted = false;
    for (const d of disposers) d({});
    return runNewVersion();
  }
}

const text = (content: string) => ({ type: "text" as const, content });
const version = (title: string): LiveSet => ({
  configs: { order: { small: text(title) }, weather: { small: text(`${title} 21°`) } },
  activities: [{ id: "ride-42", title }],
});

describe("liveWidgets", () => {
  /**
   * Given a production build (no `import.meta.hot`),
   * When the dev module runs,
   * Then nothing is built and nothing is sent.
   */
  it("is a no-op without a hot context", async () => {
    const build = vi.fn(() => version("v1"));
    await liveWidgets(undefined, build);
    expect(build).not.toHaveBeenCalled();
    expect(calls).toStrictEqual([]);
  });

  /**
   * Given a dev module previewing two widgets and an activity,
   * When it loads, is edited (accepted update), and is edited again while the second
   * version's calls are still in flight,
   * Then the load sends every config and the activity, the update sends the new layout, and
   * the replaced in-flight version stops after its current call while the newest one is sent.
   */
  it("applies on load, re-applies on an accepted update, stops when disposed", async () => {
    const hot = new FakeHot();
    const group = "group.test";

    // Load.
    await liveWidgets(hot, () => version("v1"), { group });
    expect(calls).toStrictEqual([
      { cmd: "set_widget_config", args: { config: { small: text("v1") }, group, widgetId: "order", skipReload: false, instance: null } },
      { cmd: "set_widget_config", args: { config: { small: text("v1 21°") }, group, widgetId: "weather", skipReload: false, instance: null } },
      { cmd: "start_activity", args: { content: { id: "ride-42", title: "v1" }, group } },
    ]);

    // An accepted edit re-applies with the new layout.
    calls.length = 0;
    await hot.update(() => liveWidgets(hot, () => version("v2"), { group }));
    expect(calls.map((c) => [c.cmd, c.args.config ?? c.args.content])).toStrictEqual([
      ["set_widget_config", { small: text("v2") }],
      ["set_widget_config", { small: text("v2 21°") }],
      ["start_activity", { id: "ride-42", title: "v2" }],
    ]);

    // v3's first call hangs; v4 replaces v3 meanwhile.
    calls.length = 0;
    let release!: () => void;
    gate = new Promise((r) => (release = r));
    const firstCall = new Promise<void>((r) => (onCall = r));
    const v3 = hot.update(() => liveWidgets(hot, () => version("v3"), { group }));
    await firstCall;
    onCall = null;
    expect(calls).toHaveLength(1);
    const v4 = hot.update(() => liveWidgets(hot, () => version("v4"), { group }));
    gate = null;
    release();
    await Promise.all([v3, v4]);
    const sent = calls.map((c) => JSON.stringify(c.args.config ?? c.args.content));
    expect(sent.filter((s) => s.includes("v3"))).toStrictEqual([JSON.stringify({ small: text("v3") })]);
    expect(sent.filter((s) => s.includes("v4"))).toHaveLength(3);
  });

  /**
   * Given a module whose build throws, and one whose config the plugin rejects,
   * When each loads,
   * Then the error reaches `onError`, the promise resolves, and an HMR update still applies.
   */
  it("reports failures without breaking HMR", async () => {
    const hot = new FakeHot();
    const errors: unknown[] = [];
    const onError = (e: unknown) => errors.push(e);

    await liveWidgets(hot, () => {
      throw new Error("syntax");
    }, { onError });
    await hot.update(() => liveWidgets(hot, () => ({ configs: { broken: { small: text("x") } } }), { onError }));
    expect(errors.map((e) => (e as Error).message)).toStrictEqual(["syntax", "invalid config"]);

    calls.length = 0;
    await hot.update(() => liveWidgets(hot, () => ({ configs: { order: { small: text("ok") } } }), { onError }));
    expect(calls.map((c) => c.args.widgetId)).toStrictEqual(["order"]);
  });
});
