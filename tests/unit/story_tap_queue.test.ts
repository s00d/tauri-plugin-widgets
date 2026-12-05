// Story: taps queued behind an action the app had not taken (a killed app), on a mocked IPC
// with mocked events. Shared fixture: tests/fixtures/tap-queue/queue-behind-action.json.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { onWidgetAction, type WidgetActionPayload } from "../../guest-js/index";
import { fillTap } from "../../widget-src/resolve";

(globalThis as { window?: unknown }).window ??= globalThis;

afterEach(() => clearMocks());

const fx = JSON.parse(readFileSync(join(__dirname, "../fixtures/tap-queue/queue-behind-action.json"), "utf8"));

describe("onWidgetAction: queued taps", () => {
  // Given the queue the widget left (the operator, then two `$tap`s) and a handler that
  // answers the operator only once the test lets it (its own `setWidgetState`),
  // When the app gets the envelopes in one burst, with a second listener registered,
  // Then each `$tap` is applied once, after the operator's handler finished, filled from the
  // state it left, and its filled action reaches every callback before the next envelope.
  it("applies each $tap after the action before it, in order", async () => {
    let state: Record<string, unknown> = { ...fx.stateAfterTaps };
    const applied: unknown[] = [];
    mockIPC(
      async (cmd, args) => {
        if (cmd.endsWith("|poll_pending_actions")) return [];
        if (!cmd.endsWith("|apply_widget_tap")) return true;
        const a = args as { widgetId: string; tap: Record<string, unknown> };
        expect(a.widgetId).toBe(fx.widgetId);
        const f = fillTap(a.tap as never, state as never) as Record<string, unknown>;
        state = { ...state, ...(f.set as object) };
        applied.push({ state, action: f.action ?? null });
        return { state, action: f.action ?? null, payload: f.payload ?? null };
      },
      { shouldMockEvents: true },
    );
    const seen: string[][] = [[], []];
    let release!: () => void;
    const answered = new Promise<void>((r) => (release = r));
    let finish!: () => void;
    const done = new Promise<void>((r) => (finish = r));
    const stop0 = await onWidgetAction(async (d: WidgetActionPayload) => {
      seen[0].push(d.action);
      if (d.action.startsWith("op|")) {
        await answered;
        state = { ...state, ...fx.handled };
      }
    });
    const stop = await onWidgetAction((d) => {
      seen[1].push(d.action);
      if (d.action.startsWith("eq|")) finish();
    });
    for (const e of fx.queueAfterTaps) {
      await emit("widget-action", { ...e, payload: e.payload ? JSON.stringify(e.payload) : null });
    }
    // Nothing is applied while the operator's handler runs.
    expect(applied).toStrictEqual([]);
    release();
    await done;
    expect(applied).toStrictEqual(fx.applied);
    expect(seen).toStrictEqual([
      ["op|−|5|2", "eq|3|1"],
      ["op|−|5|2", "eq|3|1"],
    ]);
    stop();
    stop0();
  });
});
