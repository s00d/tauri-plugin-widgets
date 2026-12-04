// Story: an app follows placements with `onWidgetLifecycle` (ADR 0008 §2), on a mocked IPC
// with mocked events.
import { afterEach, describe, expect, it } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { onWidgetLifecycle, type WidgetLifecycleEvent } from "../../guest-js/index";

(globalThis as { window?: unknown }).window ??= globalThis;

afterEach(() => clearMocks());

describe("onWidgetLifecycle", () => {
  // Given a host that reports one placement when the listener counts itself in,
  // When the app subscribes for group "g", other groups' events arrive, the subscription
  // fails once, and the app unsubscribes,
  // Then the handler gets only "g"'s events, a failed subscribe throws and leaves no
  // listener behind, and after unlisten nothing more reaches the handler.
  it("delivers its group's events and cleans up on failure and unlisten", async () => {
    let failSync = false;
    const sent: Array<Record<string, unknown>> = [];
    mockIPC(
      async (cmd, args) => {
        if (!cmd.endsWith("|sync_widget_lifecycle")) return 1;
        sent.push(args as Record<string, unknown>);
        if (failSync) throw "no widget group";
        if ((args as { listener?: string }).listener === "add") {
          await emit("widget-lifecycle", { group: "g", kind: "added", widgetId: "w", placement: "7" });
        }
        return 1;
      },
      { shouldMockEvents: true },
    );
    const got: WidgetLifecycleEvent[] = [];
    const stop = await onWidgetLifecycle((e) => got.push(e), "g");
    await emit("widget-lifecycle", { group: "other", kind: "removed", widgetId: "w", placement: "8" });
    await emit("widget-lifecycle", {
      group: "g",
      kind: "resized",
      widgetId: "w",
      placement: "7",
      size: "large",
      previous: { widgetId: "w", placement: "7", size: "small" },
    });
    expect(got.map((e) => [e.kind, e.placement])).toStrictEqual([
      ["added", "7"],
      ["resized", "7"],
    ]);
    stop();
    await emit("widget-lifecycle", { group: "g", kind: "removed", widgetId: "w", placement: "7" });
    expect(got).toHaveLength(2);
    expect(sent.map((a) => a.listener)).toStrictEqual(["add", "remove"]);

    failSync = true;
    const late: WidgetLifecycleEvent[] = [];
    await expect(onWidgetLifecycle((e) => late.push(e))).rejects.toBe("no widget group");
    await emit("widget-lifecycle", { group: "g", kind: "added", widgetId: "w", placement: "9" });
    expect(late).toStrictEqual([]);
  });
});
