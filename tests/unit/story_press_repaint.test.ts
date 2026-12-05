// Story: a button in a live widget can be clicked. A live activity repaints every ~60 ms; a
// repaint between mouse down and up replaced the pressed button, and the browser dropped the
// `click` (Mac island: Show in Finder / Cancel / music buttons never fired with the mouse).
// The test env has no DOM: a minimal fake records the tree and the listeners.
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";

type Fake = any;
type Listeners = Record<string, Array<() => void>>;

function fakeNode(tag: string): Fake {
  const on: Listeners = {};
  const n: any = {
    tag,
    attrs: {} as Record<string, string>,
    style: {} as Record<string, string>,
    childNodes: [] as Fake[],
    textContent: "",
    classList: { add() {}, remove() {}, toggle() {}, contains: () => false },
    setAttribute(k: string, v: string) {
      n.attrs[k] = String(v);
    },
    getAttribute(k: string) {
      return k in n.attrs ? n.attrs[k] : null;
    },
    hasAttribute(k: string) {
      return k in n.attrs;
    },
    removeAttribute(k: string) {
      delete n.attrs[k];
    },
    appendChild(c: Fake) {
      n.childNodes.push(c);
      return c;
    },
    insertBefore(c: Fake) {
      n.childNodes.unshift(c);
      return c;
    },
    replaceChildren(...c: Fake[]) {
      n.childNodes = c;
    },
    querySelectorAll: () => [],
    addEventListener(type: string, f: () => void) {
      (on[type] ||= []).push(f);
    },
    fire(type: string) {
      for (const f of on[type] || []) f();
    },
    get firstChild() {
      return n.childNodes[0] ?? null;
    },
    get children() {
      return n.childNodes;
    },
  };
  return n;
}

/** All text of a fake tree, depth first. */
const text = (n: Fake): string => (n.textContent || "") + n.childNodes.map(text).join("");

const doc = fakeNode("#document");
let renderWidget: (host: Fake, config: unknown, opts?: unknown) => { destroy(): void };

beforeAll(async () => {
  vi.useFakeTimers();
  doc.createElement = fakeNode;
  doc.createElementNS = (_ns: string, tag: string) => fakeNode(tag);
  doc.getElementById = () => null;
  doc.head = fakeNode("head");
  doc.documentElement = fakeNode("html");
  vi.stubGlobal("document", doc);
  vi.stubGlobal("window", {});
  renderWidget = (await import("../../widget-src/lib")).renderWidget as any;
});

afterAll(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const frame = (label: string) => ({
  small: { type: "vstack", children: [{ type: "button", label, action: "go" }] },
});

describe("press and repaint", () => {
  // Given a live widget, When a frame arrives while the mouse button is held on it, Then the
  // pressed DOM stays until the release; after it the newest frame is drawn.
  it("a frame during a press waits for the release", () => {
    const host = fakeNode("div");
    renderWidget(host, frame("one"), { size: "small" });
    const pressed = host.childNodes[0];
    host.fire("pointerdown");
    renderWidget(host, frame("two"), { size: "small" });
    renderWidget(host, frame("three"), { size: "small" });
    expect(host.childNodes[0]).toBe(pressed);
    expect(text(host)).toContain("one");
    doc.fire("pointerup");
    expect(host.childNodes[0]).toBe(pressed);
    vi.runAllTimers();
    expect(text(host)).toContain("three");
    expect(text(host)).not.toContain("two");
  });

  // Given no press, When frames arrive, Then each is drawn at once.
  it("without a press frames draw at once", () => {
    const host = fakeNode("div");
    renderWidget(host, frame("one"), { size: "small" });
    renderWidget(host, frame("two"), { size: "small" });
    expect(text(host)).toContain("two");
  });
});
