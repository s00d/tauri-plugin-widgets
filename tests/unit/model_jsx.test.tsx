// Model: the JSX runtime against the JSON it must produce. fast-check builds a schema-valid
// element tree (every element type of schemas/widget-config.v1.json, children only where the
// element takes them, `when` / `bind`, text children, fragments, nested arrays, null / false /
// undefined / true holes), renders the same tree through the generated components with
// jsx() / jsxs() / Fragment (what the compiler emits), and the result must equal the JSON.
// A second property feeds illegal children and expects the runtime to reject them by kind.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import * as components from "tauri-plugin-widgets-api/jsx";
import { Fragment, jsx, jsxs } from "tauri-plugin-widgets-api/jsx-runtime";

/* eslint-disable @typescript-eslint/no-explicit-any */
type Json = Record<string, any>;
type Make = () => unknown;
/** A generated node: the JSON it must become, and the runtime calls that build it. */
type Node = { json: Json; make: Make };

const schema = JSON.parse(readFileSync(join(__dirname, "../../schemas/widget-config.v1.json"), "utf8"));
const defs = schema.definitions;
const variants: Json[] = defs.WidgetElement.oneOf;
const byType = new Map<string, Json>(variants.map((v) => [v.properties.type.enum[0], v]));

// Reference rules (src/codegen/jsx.rs JSX_ELEMENTS): what an element takes between its tags.
const CONTAINERS = new Set(["vstack", "hstack", "zstack", "grid", "container", "list", "link"]);
const TEXT_FIELD: Record<string, string> = { text: "content", label: "text", button: "label" };
const LEAVES = [...byType.keys()].filter((t) => !CONTAINERS.has(t) && !(t in TEXT_FIELD));

const component = new Map<string, (p: any) => unknown>(
  Object.values(components)
    .filter((c: any) => typeof c === "function" && typeof c.elementType === "string")
    .map((c: any) => [c.elementType, c]),
);

// ── Values by schema property ─────────────────────────────────────────────────────────

const str = fc.string({ maxLength: 6 });
const enumOf = (ref: string): string[] | undefined => {
  const d = defs[ref.replace("#/definitions/", "")];
  if (Array.isArray(d?.enum)) return d.enum;
  if (Array.isArray(d?.oneOf) && d.oneOf.every((o: Json) => Array.isArray(o.enum))) return d.oneOf.flatMap((o: Json) => o.enum);
  return undefined;
};
/** A value for a scalar schema property, or undefined for structured ones (left out). */
function scalar(p: Json): fc.Arbitrary<unknown> | undefined {
  const t = Array.isArray(p.type) ? p.type.find((x: string) => x !== "null") : p.type;
  if (t === "string") return str;
  if (t === "number") return fc.double({ min: -1000, max: 1000, noNaN: true });
  if (t === "integer") return fc.integer({ min: 0, max: 50 });
  if (t === "boolean") return fc.boolean();
  const ref = p.$ref ?? p.allOf?.[0]?.$ref;
  const values = ref && enumOf(ref);
  return values ? fc.constantFrom(...values) : undefined;
}
const SPECIAL = new Set(["type", "children", "template", "when", "bind"]);

const path = fc.constantFrom("data.n", "data.list", "state.on", "env.isStale", "env.family", "item.title", "index");
const cond: fc.Arbitrary<Json> = fc.letrec<{ c: Json }>((tie) => ({
  c: fc.oneof(
    { depthSize: "small" },
    fc.record({ path }),
    fc.record({ path, eq: fc.oneof(str, fc.integer(), fc.boolean()) }),
    fc.record({ path, gt: fc.integer({ min: -2, max: 2 }) }),
    fc.record({ path, exists: fc.boolean() }),
    fc.record({ not: tie("c") }),
    fc.record({ all: fc.array(tie("c"), { maxLength: 2 }) }),
    fc.record({ any: fc.array(tie("c"), { maxLength: 2 }) }),
  ),
})).c;
const bind = fc.dictionary(fc.constantFrom("value", "content", "isOn", "label", "opacity"), path, { minKeys: 1, maxKeys: 2 });

/** Schema-valid own props of `type`: every required scalar, some optional scalars, maybe
 *  `when` / `bind` where the schema has them. Text fields of text-like elements included. */
function propsOf(type: string): fc.Arbitrary<Json> {
  const v = byType.get(type)!;
  const required = new Set<string>(v.required ?? []);
  const req: Record<string, fc.Arbitrary<unknown>> = {};
  const opt: Record<string, fc.Arbitrary<unknown>> = {};
  for (const [k, p] of Object.entries<Json>(v.properties)) {
    if (SPECIAL.has(k) && !(type === "use" && k === "template")) continue;
    const a = scalar(p);
    if (required.has(k)) req[k] = a ?? fc.constant(type === "repeat" ? "data.list" : {});
    else if (a) opt[k] = a;
  }
  if ("when" in v.properties) opt.when = cond;
  if ("bind" in v.properties) opt.bind = bind;
  const optional = Object.keys(opt);
  return fc
    .tuple(fc.record(req), fc.subarray(optional, { maxLength: Math.min(3, optional.length) }).chain((keys) => fc.record(Object.fromEntries(keys.map((k) => [k, opt[k]])))))
    .map(([r, o]) => ({ ...r, ...o }));
}

// ── Children encodings (what JSX source can look like for the same children) ───────────

const hole = fc.constantFrom(null, false, undefined, true);
type Wrap = "plain" | "array" | "fragment" | "nested";
const wrap = fc.constantFrom<Wrap>("plain", "array", "fragment", "nested");
const wrapped = (w: Wrap, c: unknown): unknown =>
  w === "plain" ? c : w === "array" ? [c] : w === "fragment" ? jsx(Fragment as any, { children: c }) : [[jsx(Fragment as any, { children: [c, null] })]];
/** The `children` prop the compiler passes: one child as is (`jsx`), several as an array (`jsxs`). */
const childrenProp = (items: unknown[]) => (items.length === 1 ? items[0] : items);
const call = (type: string, props: Json, items: unknown[] | undefined): unknown => {
  const c = component.get(type)!;
  if (items === undefined || items.length === 0) return jsx(c as any, props);
  const children = childrenProp(items);
  return Array.isArray(children) ? jsxs(c as any, { ...props, children }) : jsx(c as any, { ...props, children });
};

type Slot = { node: Node; wrap: Wrap; hole: unknown | "none" };
const encode = (slots: Slot[]): unknown[] =>
  slots.flatMap((s) => [...(s.hole === "none" ? [] : [s.hole]), wrapped(s.wrap, s.node.make())]);

/** Text children: the field split into pieces; digit runs may be numbers (`{eta}`). */
const pieces = (s: string, cuts: number[]): unknown[] => {
  const at = [...new Set(cuts.map((c) => c % (s.length + 1)))].sort((a, b) => a - b);
  const out: unknown[] = [];
  let from = 0;
  for (const c of [...at, s.length]) {
    const p = s.slice(from, c);
    from = c;
    if (p === "") continue;
    out.push(/^[1-9][0-9]{0,5}$/.test(p) ? Number(p) : p);
  }
  return out.length ? out : [s];
};

// ── The tree ───────────────────────────────────────────────────────────────────────────

const tree = fc.letrec<{ node: Node }>((tie) => {
  const slots = fc.array(fc.record({ node: tie("node"), wrap, hole: fc.oneof(fc.constant("none" as const), hole) }), { maxLength: 3 });
  const container = fc.constantFrom(...CONTAINERS).chain((type) =>
    fc.tuple(propsOf(type), slots, fc.array(hole, { maxLength: 2 })).map(([props, ch, trailing]): Node => {
      const kids = ch.map((s) => s.node.json);
      return {
        json: { type, ...props, ...(kids.length ? { children: kids } : {}) },
        make: () => call(type, props, [...encode(ch), ...trailing]),
      };
    }),
  );
  const textLike = fc.constantFrom(...Object.keys(TEXT_FIELD)).chain((type) =>
    fc.tuple(propsOf(type), fc.boolean(), fc.array(fc.nat(), { maxLength: 3 }), fc.array(hole, { maxLength: 2 })).map(([props, asChildren, cuts, holes]): Node => {
      const field = TEXT_FIELD[type];
      const text = props[field] as string;
      const { [field]: _, ...rest } = props;
      return {
        json: { type, ...props },
        make: () => (asChildren ? call(type, rest, [...holes, ...pieces(text, cuts)]) : call(type, props, holes)),
      };
    }),
  );
  const leaf = fc.constantFrom(...LEAVES.filter((t) => t !== "repeat")).chain((type) =>
    fc.tuple(propsOf(type), fc.array(hole, { maxLength: 2 })).map(([props, holes]): Node => ({
      json: { type, ...props },
      make: () => call(type, props, holes),
    })),
  );
  // `repeat` carries its template as a prop (an element built first, like any JSX value).
  const repeat = fc.tuple(propsOf("repeat"), tie("node")).map(([props, t]): Node => ({
    json: { type: "repeat", ...props, template: t.json },
    make: () => call("repeat", { ...props, template: t.make() }, []),
  }));
  return { node: fc.oneof({ depthSize: "small", withCrossShrink: true }, leaf, textLike, container, repeat) };
}).node;

describe("JSX runtime vs the JSON model", () => {
  it("the model's categories cover every schema element type, each with a component", () => {
    expect([...CONTAINERS, ...Object.keys(TEXT_FIELD), ...LEAVES].sort()).toStrictEqual([...byType.keys()].sort());
    expect([...component.keys()].sort()).toStrictEqual([...byType.keys()].sort());
  });

  it("any schema-valid tree renders through jsx() / jsxs() / Fragment to exactly its JSON", () => {
    fc.assert(
      fc.property(tree, (n) => {
        expect(n.make()).toStrictEqual(n.json);
      }),
      { numRuns: 400 },
    );
  });

  it("a top-level fragment is the flat array of its elements, holes dropped", () => {
    fc.assert(
      fc.property(fc.array(fc.tuple(tree, hole), { maxLength: 4 }), (xs) => {
        const out = jsx(Fragment as any, { children: xs.flatMap(([n, h]) => [h, n.make()]) });
        expect(out).toStrictEqual(xs.map(([n]) => n.json));
      }),
      { numRuns: 100 },
    );
  });

  // Illegal children, by kind: what the element takes decides the error.
  type Bad = { why: RegExp; make: Make };
  const someElement = tree.map((n) => n.make);
  const textPiece = fc.oneof(fc.string({ minLength: 1, maxLength: 4 }), fc.integer({ min: 0, max: 99 }));
  const leafWithChildren = fc
    .tuple(fc.constantFrom(...LEAVES).chain((t) => propsOf(t).map((p) => [t, p] as const)), fc.oneof(someElement, textPiece.map((x) => () => x)))
    .map(([[type, props], child]): Bad => ({ why: /takes no children/, make: () => call(type, props, [child()]) }));
  const containerWithText = fc
    .tuple(fc.constantFrom(...CONTAINERS).chain((t) => propsOf(t).map((p) => [t, p] as const)), fc.array(someElement, { maxLength: 2 }), textPiece)
    .map(([[type, props], els, txt]): Bad => ({ why: /wrap text in <Text>/, make: () => call(type, props, [...els.map((e) => e()), txt]) }));
  const textWithElement = fc
    .tuple(fc.constantFrom(...Object.keys(TEXT_FIELD)).chain((t) => propsOf(t).map((p) => [t, p] as const)), someElement, fc.array(textPiece, { maxLength: 2 }))
    .map(([[type, props], el, txt]): Bad => {
      const { [TEXT_FIELD[type]]: _, ...rest } = props;
      return { why: /takes text children, not elements/, make: () => call(type, rest, [...txt, el()]) };
    });
  const textFieldAndChildren = fc
    .tuple(fc.constantFrom(...Object.keys(TEXT_FIELD)).chain((t) => propsOf(t).map((p) => [t, p] as const)), textPiece)
    .map(([[type, props], txt]): Bad => ({ why: /or children, not both/, make: () => call(type, props, [txt]) }));

  it("illegal children are rejected with the error of their kind", () => {
    fc.assert(
      fc.property(fc.oneof(leafWithChildren, containerWithText, textWithElement, textFieldAndChildren), (bad) => {
        expect(bad.make).toThrow(TypeError);
        expect(bad.make).toThrow(bad.why);
      }),
      { numRuns: 300 },
    );
  });
});

// ── Controls and quick actions (ADR 0010) ────────────────────────────────────────────

describe("control / quick-action JSX against hand JSON", () => {
  const id = fc.stringMatching(/^[a-z][a-z0-9._-]{0,6}$/);
  const common = fc.record(
    {
      id,
      title: str,
      systemName: str,
      displayName: str,
      tint: fc.constantFrom("#FF0000", { light: "#000000", dark: "#FFFFFF" }),
      action: str,
      payload: fc.jsonValue({ maxDepth: 1 }),
      requiresAuth: fc.boolean(),
      stateOf: id,
    },
    { requiredKeys: ["id", "title", "systemName"] },
  );
  const toggle = fc.tuple(common, fc.record({ isOn: fc.boolean(), systemNameOn: str }, { requiredKeys: [] })).map(([a, b]) => ({ ...a, ...b }));
  const quick = fc.record({ id, title: str, subtitle: str, url: str, payload: fc.jsonValue({ maxDepth: 1 }) }, { requiredKeys: ["id", "title"] });

  // Given random props, when <ControlToggle> / <ControlButton> / <QuickAction> render through
  // jsx(), then the value is exactly the props with `kind` filled in (no `children`).
  it("components return the JSON object with kind", () => {
    fc.assert(
      fc.property(toggle, common, quick, (t, b, q) => {
        expect(jsx(components.ControlToggle as any, { ...t, children: undefined })).toStrictEqual({ kind: "toggle", ...t });
        expect(jsx(components.ControlButton as any, b)).toStrictEqual({ kind: "button", ...b });
        expect(jsx(components.QuickAction as any, q)).toStrictEqual({ ...q });
      }),
    );
  });

  // Given a declaration, when the kit builds a control, then data / state / strings /
  // defaultLocale are added and the helpers make placeholders.
  it("defineControl adds the declaration", () => {
    const kit = components.defineControl({ state: { on: false }, strings: { en: { l: "Lights" } }, defaultLocale: "en" });
    const c = kit.jsx.ControlToggle({ id: "l", title: kit.t("l"), systemName: "s", bind: { isOn: "state.on" } });
    expect(c).toStrictEqual({
      kind: "toggle",
      id: "l",
      title: "{{t.l}}",
      systemName: "s",
      bind: { isOn: "state.on" },
      state: { on: false },
      strings: { en: { l: "Lights" } },
      defaultLocale: "en",
    });
    expect(kit.config({ id: "b", kind: "button", title: kit.ref("state.on"), systemName: "s" }).title).toBe("{{state.on}}");
  });
});
