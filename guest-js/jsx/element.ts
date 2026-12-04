/**
 * The runtime every element component calls: props → the element's JSON, and the path
 * handles of `<Repeat>` / templates (`item.title` → `"item.title"` as a path,
 * `"{{item.title}}"` anywhere else).
 *
 * @module
 */

import type { WidgetElement } from "../generated/widget-types";
import { flattenChildren } from "../jsx-runtime";

/** What an element takes between its tags: other elements, text into a field, or nothing
 *  (the default). */
export type ChildRule = "elements" | { text: string };

/**
 * The JSON of one element: `type`, then the text of a text-like element, then the props in
 * source order, then `children` (the order hand-written layouts use). Handles become paths
 * in `bind` / `when` and `{{path}}` placeholders elsewhere; `undefined` props are left out.
 */
export function element(type: WidgetElement["type"], props: object | null | undefined, rule?: ChildRule): WidgetElement {
  const { children, ...fields } = normalize((props ?? {}) as Record<string, unknown>);
  const items = flattenChildren(children);
  const text = typeof rule === "object" ? rule.text : undefined;
  const out: Record<string, unknown> = { type };
  if (items.length > 0 && text) {
    if (items.some((c) => typeof c === "object")) throw new TypeError(`<${type}> takes text children, not elements`);
    if (fields[text] !== undefined) throw new TypeError(`<${type}>: give \`${text}\` or children, not both`);
    out[text] = items.join("");
  }
  for (const [k, v] of Object.entries(fields)) if (v !== undefined) out[k] = v;
  if (items.length === 0 || text) return out as unknown as WidgetElement;
  if (rule !== "elements") throw new TypeError(`<${type}> takes no children`);
  if (items.some((c) => typeof c !== "object")) throw new TypeError(`<${type}> takes elements as children; wrap text in <Text>`);
  out.children = items;
  return out as unknown as WidgetElement;
}

// ── Handles ──────────────────────────────────────────────────────────────────────────

/** A `repeat` loop variable (its item and `index`) or a template's `arg`, while its JSX
 *  runs. */
export interface Scope {
  readonly name: string;
  readonly kind: "repeat" | "arg";
}

const HANDLE = Symbol("tauri-plugin-widgets.handle");

interface HandleInfo {
  readonly path: string;
  readonly scope: Scope;
  readonly index: boolean;
}

/** Scopes whose render function is running, innermost last. */
const active: Scope[] = [];

/** The handle of `path` in `scope` (`index`: the loop's `index`, which has no fields). */
export function makeHandle(path: string, scope: Scope, index = false): unknown {
  const info: HandleInfo = { path, scope, index };
  return new Proxy(Object.create(null), {
    get(_, key) {
      if (key === HANDLE) return info;
      if (key === Symbol.toPrimitive) return () => `{{${pathOf(info)}}}`;
      return typeof key === "string" && !index ? makeHandle(`${path}.${key}`, scope) : undefined;
    },
  });
}

function handleInfo(v: unknown): HandleInfo | undefined {
  return typeof v === "object" && v !== null ? ((v as Record<symbol, HandleInfo | undefined>)[HANDLE] ?? undefined) : undefined;
}

/** The path of a handle, if it still means what it meant where it was made. */
function pathOf(info: HandleInfo): string {
  const at = active.lastIndexOf(info.scope);
  if (at < 0) throw new TypeError(`\`${info.path}\` is used outside the <Repeat> / template that gave it`);
  const hidden = active.slice(at + 1).find((s) => (info.index ? s.kind === "repeat" : s.name === info.scope.name));
  if (hidden) {
    const what = info.index ? "`index`" : `\`${info.scope.name}\``;
    throw new TypeError(`${what} of an outer scope is hidden by an inner <Repeat as="${hidden.name}">; give one of them another \`as\``);
  }
  return info.path;
}

/** A path position: a handle becomes its path. */
export function asPath(v: unknown): unknown {
  const h = handleInfo(v);
  return h ? pathOf(h) : v;
}

/** Any other position: handles become `{{path}}`, deep in plain objects and arrays. */
function asValue(v: unknown): unknown {
  const h = handleInfo(v);
  if (h) return `{{${pathOf(h)}}}`;
  if (Array.isArray(v)) return v.map(asValue);
  if (isPlain(v)) return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, asValue(x)]));
  return v;
}

/** Children are elements (already built) or text: only handles change. */
function asChild(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(asChild);
  const h = handleInfo(v);
  return h ? `{{${pathOf(h)}}}` : v;
}

const isPlain = (v: unknown): v is Record<string, unknown> =>
  typeof v === "object" && v !== null && Object.getPrototypeOf(v) === Object.prototype;

/** `when` with handle paths replaced, recursively through `all` / `any` / `not`. */
export function asWhen(w: unknown): unknown {
  if (!isPlain(w)) return w;
  return Object.fromEntries(
    Object.entries(w).map(([k, x]) => [
      k,
      k === "path" ? asPath(x) : (k === "all" || k === "any") && Array.isArray(x) ? x.map(asWhen) : k === "not" ? asWhen(x) : x,
    ]),
  );
}

function normalize(props: Record<string, unknown>): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(props)) {
    if (k === "bind" && isPlain(v)) out[k] = Object.fromEntries(Object.entries(v).map(([f, x]) => [f, asPath(x)]));
    else if (k === "when") out[k] = asWhen(v);
    else if (k === "children") out[k] = asChild(v);
    else out[k] = asValue(v);
  }
  return out;
}

/** Run `render` with `scope` active; it must give one element. */
export function within(scope: Scope, what: string, render: () => unknown): WidgetElement {
  active.push(scope);
  let out: unknown;
  try {
    out = render();
  } finally {
    active.pop();
  }
  if (typeof out !== "object" || out === null || Array.isArray(out)) throw new TypeError(`${what} must return one element`);
  return out as WidgetElement;
}
