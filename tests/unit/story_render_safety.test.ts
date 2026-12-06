// Story: widget JSON never breaks the built-in renderer (widget-src). Shared inputs of every
// port (`tests/fixtures/render-safety/extremes.json`): zero, inverted and huge spans, negative
// and huge sizes, bars and charts inside a `link`. A browser drops an invalid length
// ("-500%", "Infinity%", a negative dash) and draws the default instead (a full bar), so the
// renderer must not produce one. The test env has no DOM: a minimal fake records what is set.
import { readFileSync } from "node:fs";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";

type Fake = {
  tag: string;
  attrs: Record<string, string>;
  style: Record<string, string>;
  childNodes: Fake[];
};

function fakeNode(tag: string): Fake {
  const n: any = {
    tag,
    attrs: {},
    style: {},
    childNodes: [],
    textContent: "",
    setAttribute(k: string, v: string) {
      n.attrs[k] = String(v);
    },
    getAttribute(k: string) {
      return k in n.attrs ? n.attrs[k] : null;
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
    get firstChild() {
      return n.childNodes[0] ?? null;
    },
    get children() {
      return n.childNodes;
    },
  };
  return n;
}

const fixture = JSON.parse(readFileSync("tests/fixtures/render-safety/extremes.json", "utf8"));

/** Lengths a browser rejects when negative or not finite (the rest may be negative). */
const LENGTH_STYLES = ["width", "height", "minWidth", "minHeight", "maxWidth", "borderRadius", "aspectRatio"];
const LENGTH_ATTRS = ["width", "height", "r", "stroke-width", "stroke-dasharray"];

/** Numbers in a CSS / SVG value ("12.5px", "50.0, 100", "Infinity%", "NaN"). */
function numbers(v: string): number[] {
  return (v.match(/-?(?:Infinity|NaN|\d+(?:\.\d+)?(?:e[+-]?\d+)?|\.\d+)/gi) || []).map(Number);
}

function bad(n: Fake, path: string, out: string[]): void {
  for (const k of LENGTH_STYLES) {
    const v = n.style[k];
    if (v && numbers(v).some((x) => !Number.isFinite(x) || x < 0)) out.push(`${path} style.${k}=${v}`);
  }
  for (const k of LENGTH_ATTRS) {
    const v = n.attrs[k];
    if (v != null && numbers(v).some((x) => !Number.isFinite(x) || x < 0)) out.push(`${path} ${k}=${v}`);
  }
  n.childNodes.forEach((c, i) => bad(c, `${path}/${c.tag}[${i}]`, out));
}

let renderEl: (d: any) => Fake;

beforeAll(async () => {
  vi.useFakeTimers({ now: fixture.nowMs });
  vi.stubGlobal("document", {
    createElement: fakeNode,
    createElementNS: (_ns: string, tag: string) => fakeNode(tag),
    documentElement: fakeNode("html"),
  });
  vi.stubGlobal("window", {});
  renderEl = (await import("../../widget-src/render/element")).renderEl as any;
});

afterAll(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("render safety", () => {
  // Given each fixture element, When the renderer draws it, Then nothing throws and no width,
  // height, radius, stroke width or dash length is negative, NaN or infinite.
  it("extreme inputs draw finite, non-negative lengths", () => {
    const found: string[] = [];
    fixture.elements.forEach((el: any, i: number) => {
      let node: Fake;
      try {
        node = renderEl(structuredClone(el));
      } catch (e) {
        found.push(`#${i} ${JSON.stringify(el)} threw ${e}`);
        return;
      }
      const out: string[] = [];
      bad(node, node.tag, out);
      if (out.length) found.push(`#${i} ${JSON.stringify(el)}: ${out.join("; ")}`);
    });
    expect(found).toStrictEqual([]);
  });

  // Given a button, When the renderer draws it (a <div>), Then it says it is a button: screen
  // readers and UI automation saw a group with a text (Windows desktop widget: the calculator
  // keys were not buttons), and its aria-disabled meant nothing without a role.
  it("a button is announced as a button", () => {
    for (const el of [
      { type: "button", label: "7", action: "key" },
      { type: "button", label: "Off", action: "key", disabled: true },
    ]) {
      expect(renderEl(structuredClone(el)).attrs.role).toBe("button");
    }
  });
});
