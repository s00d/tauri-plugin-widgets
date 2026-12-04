// Story: a `refresh: "source"` tap in the built-in renderer (ADR 0008 §5). The tap writes
// `set` first, then asks the host to fetch the source again, then sends `action`.
import { describe, expect, it } from "vitest";
import { boundTap, setRenderSession } from "../../widget-src/ctx";

const settle = () => new Promise((r) => setTimeout(r, 0));

describe("refresh tap", () => {
  // Given a button with set, refresh and action, When it is tapped, Then the state write,
  // the refresh and the action run in that order, each once.
  it("set, then refresh, then action", async () => {
    const calls: string[] = [];
    setRenderSession({
      onSet: async () => void calls.push("set"),
      onRefresh: async () => void calls.push("refresh"),
      onAction: (a) => void calls.push("action:" + a),
    });
    const tap = boundTap({ set: { n: "$inc" }, refresh: "source", action: "go" });
    tap();
    await settle();
    expect(calls).toStrictEqual(["set", "refresh", "action:go"]);
  });

  // Given a failing refresh (throttled host, no source), When tapped, Then the action still goes.
  it("a failing refresh does not stop the action", async () => {
    const calls: string[] = [];
    setRenderSession({
      onRefresh: () => Promise.reject(new Error("throttled")),
      onAction: (a) => void calls.push("action:" + a),
    });
    const err = console.error;
    console.error = () => {};
    boundTap({ refresh: "source", action: "go" })();
    await settle();
    console.error = err;
    expect(calls).toStrictEqual(["action:go"]);
  });

  // Given an element without `refresh` (or another value), When tapped, Then no refresh.
  it("no refresh without refresh: source", async () => {
    let n = 0;
    setRenderSession({ onRefresh: () => void n++ });
    boundTap({ set: { a: 1 } })();
    boundTap({ refresh: "other" })();
    await settle();
    expect(n).toBe(0);
  });
});
