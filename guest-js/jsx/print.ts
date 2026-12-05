/**
 * `toJsx`: a `WidgetConfig` printed as a typed JSX module (`defineWidget` + the element
 * components). Evaluating the module gives back the config: equal value for value, and
 * byte for byte when the JSON is in the order JSX builds it — `version`, `data`, `state`,
 * `strings`, `defaultLocale`, `templates`, the layouts, the rest; in an element `type`, its
 * props, `children` last (and never empty); in a `repeat` `each`, `as`, `limit`, `when`,
 * `template`. Anything JSX cannot build in that order stays an object literal in place.
 *
 * Inside `<Repeat>` and templates, paths of the loop variable / `index` / `arg` become
 * handles (`bind={{ isOn: task.done }}`, `{task.title}`); they compile to the same strings.
 *
 * @module
 */

import type { WidgetConfig } from "../generated/widget-types";
import * as elements from "./elements";

type Obj = Record<string, unknown>;

/** Element type → component name, from the generated components. */
const COMPONENT = new Map<string, string>(
  Object.entries(elements).flatMap(([name, c]) => {
    const t = (c as { elementType?: unknown }).elementType;
    return typeof c === "function" && typeof t === "string" ? [[t, name] as const] : [];
  }),
);
/** What an element takes between its tags (`src/codegen/jsx.rs`): elements, or text into a field. */
const ELEMENT_CHILDREN = new Set(["vstack", "hstack", "zstack", "grid", "container", "list", "link"]);
const TEXT_FIELD: Record<string, string> = { text: "content", label: "text", button: "label" };
const LAYOUTS = ["small", "medium", "large", "extraLarge", "extraLargePortrait", "accessory"];
const HEAD = ["data", "state", "strings", "defaultLocale", "templates"];
const REPEAT_KEYS = ["type", "each", "as", "limit", "when", "template"];
const KIT = "widget";
const WIDTH = 100;

const RESERVED = new Set(
  ("break case catch class const continue debugger default delete do else enum export extends false finally for function if " +
    "import in instanceof new null return super switch this throw true try typeof var void while with yield let static " +
    "implements interface package private protected public await async of undefined arguments eval").split(" "),
);
const IDENT = /^[A-Za-z_$][\w$]*$/;
const isIdent = (s: string) => IDENT.test(s) && !RESERVED.has(s);
const isPlain = (v: unknown): v is Obj => typeof v === "object" && v !== null && !Array.isArray(v);
/** Lone surrogates, controls, line separators: such text goes through a JS string literal. */
const UNSAFE = /[\u0000-\u001f\u007f-\u009f\u2028\u2029]|[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/;
const PLACEHOLDER = /\{\{([^{}]*)\}\}/g;

/** A JS string literal; line separators escaped (JSON leaves them raw). */
const quote = (s: unknown): string => (JSON.stringify(s) ?? "undefined").replace(/[\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16)}`);
const propKey = (k: string) => (k === "__proto__" ? `["__proto__"]` : IDENT.test(k) ? k : quote(k));
const num = (n: number) => (Object.is(n, -0) ? "-0" : String(n));
const pad = (n: number) => " ".repeat(n);

/** A loop variable (`repeat`) or `arg` (template) while its body prints. `param` is the JS
 *  name of its handle, `null` when its body is an object literal (no handles there). */
interface Scope {
  name: string;
  kind: "repeat" | "arg";
  param: string | null;
  index: string | null;
  usedItem: boolean;
  usedIndex: boolean;
}

/**
 * Print `config` as a TSX module: `export const widget = defineWidget({ data, state,
 * strings, defaultLocale, templates })`, the components it uses from `widget.jsx`, and
 * `export default widget.config({ small, medium, … }, { version, … })`.
 *
 * @example
 * ```ts
 * import { toJsx } from "tauri-plugin-widgets-api/jsx";
 * toJsx({ version: 1, small: { type: "text", content: "Hi" } });
 * // … export default widget.config({ small: <Text>Hi</Text> }, { version: 1 });
 * ```
 */
export function toJsx(config: WidgetConfig): string {
  return new Printer(config as unknown as Obj).module();
}

class Printer {
  private scopes: Scope[] = [];
  /** Components (and `ref`) the section being printed uses. */
  private used = new Set<string>();
  /** `ref` of the section: `widget.ref` in layouts, the template's `ref` in a template. */
  private ref = `${KIT}.ref`;
  private readonly argTypes: Map<string, string>;

  constructor(private readonly config: Obj) {
    this.argTypes = argTypes(config);
  }

  module(): string {
    const c = this.config;
    const decl: string[] = [];
    for (const k of HEAD) {
      if (!(k in c)) continue;
      const v = k === "templates" && isPlain(c[k]) ? this.templates(c[k] as Obj, 2) : this.lit(c[k], 2);
      decl.push(`  ${k}: ${v},`);
    }
    this.used = new Set();
    const layouts: string[] = [];
    const options: string[] = [];
    for (const [k, v] of Object.entries(c)) {
      if (HEAD.includes(k)) continue;
      if (LAYOUTS.includes(k)) layouts.push(`  ${propKey(k)}: ${this.layout(v, 2)},`);
      else options.push(`  ${propKey(k)}: ${this.option(k, v, 2)},`);
    }
    const components = [...this.used].filter((n) => n !== "ref").sort();
    const head = ["/** @jsxImportSource tauri-plugin-widgets-api */"];
    head.push(`import { defineWidget${c.templates !== undefined && isPlain(c.templates) ? ", type PathHandle" : ""} } from "tauri-plugin-widgets-api/jsx";`, "");
    head.push(decl.length ? `export const ${KIT} = defineWidget({\n${decl.join("\n")}\n});` : `export const ${KIT} = defineWidget({});`);
    if (components.length) head.push(`const { ${components.join(", ")} } = ${KIT}.jsx;`);
    const call = options.length
      ? `${KIT}.config(\n  ${layouts.length ? `{\n${indent(layouts, 2)}\n  }` : "{}"},\n  {\n${indent(options, 2)}\n  },\n)`
      : `${KIT}.config({${layouts.length ? `\n${layouts.join("\n")}\n` : ""}})`;
    return `${head.join("\n")}\n\nexport default ${call};\n`;
  }

  // ── Templates ──────────────────────────────────────────────────────────────────────

  private templates(t: Obj, ind: number): string {
    const out: string[] = [];
    for (const [name, el] of Object.entries(t)) {
      const outer = this.used;
      this.used = new Set();
      this.ref = "ref";
      const scope: Scope = { name: "arg", kind: "arg", param: "arg", index: null, usedItem: false, usedIndex: false };
      this.scopes.push(scope);
      const body = this.layout(el, ind + 2, true);
      this.scopes.pop();
      const ui = [...this.used].sort();
      this.used = outer;
      this.ref = `${KIT}.ref`;
      const type = this.argTypes.get(name) ?? "{}";
      const params = `arg: PathHandle<${type}>${ui.length ? `, { ${ui.join(", ")} }` : ""}`;
      out.push(`${pad(ind + 2)}${propKey(name)}: (${params}) => ${body},`);
    }
    return out.length ? `{\n${out.join("\n")}\n${pad(ind)}}` : "{}";
  }

  // ── Elements ───────────────────────────────────────────────────────────────────────

  /** A layout position: JSX for an element, the value as is otherwise; `arrow`: the body
   *  of an arrow function (an object literal goes in parentheses). */
  private layout(v: unknown, ind: number, arrow = false): string {
    const e = isPlain(v) ? this.element(v, ind + 2) : "";
    if (e.startsWith("<") && e.includes("\n")) return `(\n${pad(ind + 2)}${e}\n${pad(ind)})`;
    if (e.startsWith("<")) return e;
    const out = isPlain(v) ? this.element(v, ind) : this.lit(v, ind);
    return arrow ? `(${out})` : out;
  }

  /** An element as JSX, or as an object literal when JSX cannot build it in this order. */
  private element(el: Obj, ind: number): string {
    const keys = Object.keys(el);
    const type = el.type;
    const name = typeof type === "string" ? COMPONENT.get(type) : undefined;
    if (!name || keys[0] !== "type" || keys.some((k) => k === "key" || k === "__proto__" || !IDENT.test(k))) return this.raw(el, ind);
    if (type === "repeat") return this.repeat(el, ind) ?? this.raw(el, ind);
    const children = el.children;
    const takesElements = ELEMENT_CHILDREN.has(type as string);
    if (children !== undefined) {
      const ok = takesElements && keys[keys.length - 1] === "children" && Array.isArray(children) && children.length > 0 && children.every(isPlain);
      if (!ok) return this.raw(el, ind);
    }
    const field = TEXT_FIELD[type as string];
    const textChild = field !== undefined && keys[1] === field && typeof el[field] === "string" && el[field] !== "";
    const attrs = keys.filter((k) => k !== "type" && k !== "children" && !(textChild && k === field)).map((k) => this.attr(k, el[k], ind));
    this.used.add(name);
    if (textChild) return this.tag(name, attrs, ind, this.textChildren(el[field] as string));
    if (children === undefined) return this.tag(name, attrs, ind);
    return this.tag(name, attrs, ind, undefined, (children as Obj[]).map((c) => this.child(c, ind + 2)));
  }

  /** A child between tags: JSX, or `{literal}`. */
  private child(el: Obj, ind: number): string {
    const e = this.element(el, ind);
    return e.startsWith("<") ? e : `{${e}}`;
  }

  /** `<Repeat each as limit when>{(item, index) => template}</Repeat>`, or `undefined` when
   *  the keys are not in the order `<Repeat>` builds. */
  private repeat(el: Obj, ind: number): string | undefined {
    const keys = Object.keys(el);
    let at = 0;
    for (const k of keys) {
      const i = REPEAT_KEYS.indexOf(k, at);
      if (i < 0) return undefined;
      at = i + 1;
    }
    if (!("each" in el) || keys[keys.length - 1] !== "template" || !isPlain(el.template)) return undefined;
    const as = el.as;
    if (as !== undefined && (typeof as !== "string" || as === "")) return undefined;
    const jsonName = (as as string | undefined) ?? "item";
    const taken = new Set([...COMPONENT.values(), KIT, "ref", "index", ...this.scopes.flatMap((s) => (s.param ? [s.param] : []))]);
    let param = isIdent(jsonName) && !taken.has(jsonName) ? jsonName : "item";
    for (let n = 2; taken.has(param); n++) param = `item${n}`;
    const scope: Scope = { name: jsonName, kind: "repeat", param, index: "index", usedItem: false, usedIndex: false };
    const attrs = ["each", "as", "limit", "when"].filter((k) => k in el).map((k) => this.attr(k, el[k], ind));
    this.scopes.push(scope);
    const body = this.layout(el.template, ind + 2, true);
    this.scopes.pop();
    const params = scope.usedIndex ? `${scope.usedItem ? param : `_${param}`}, index` : scope.usedItem ? param : "";
    this.used.add("Repeat");
    return this.tag("Repeat", attrs, ind, undefined, [`{(${params}) => ${body}}`]);
  }

  /** An element as an object literal; elements inside (`children`, `template`) still JSX. */
  private raw(el: Obj, ind: number): string {
    const blocked = el.type === "repeat" ? this.opaque(el) : null;
    if (blocked) this.scopes.push(blocked);
    const out = this.lit(el, ind, (k, v, i) => {
      if (k === "children" && Array.isArray(v) && v.every(isPlain)) return this.list(v.map((c) => this.element(c as Obj, i + 2)), i);
      if (k === "template" && el.type === "repeat" && isPlain(v)) return this.element(v, i);
      return undefined;
    });
    if (blocked) this.scopes.pop();
    return out;
  }

  /** The scope of a `repeat` printed as a literal: its names stay strings inside. */
  private opaque(el: Obj): Scope {
    const name = typeof el.as === "string" && el.as !== "" ? el.as : "item";
    return { name, kind: "repeat", param: null, index: null, usedItem: false, usedIndex: false };
  }

  private tag(name: string, attrs: string[], ind: number, text?: string, kids?: string[]): string {
    const flat = attrs.length ? ` ${attrs.join(" ")}` : "";
    const oneLine = !attrs.some((a) => a.includes("\n")) && ind + name.length + flat.length + 2 + (text ? text.length + name.length + 3 : 0) <= WIDTH;
    const open = oneLine ? `<${name}${flat}` : `<${name}\n${attrs.map((a) => `${pad(ind + 2)}${a}`).join("\n")}\n${pad(ind)}`;
    if (text !== undefined) return oneLine ? `${open}>${text}</${name}>` : `${open}>\n${pad(ind + 2)}${text}\n${pad(ind)}</${name}>`;
    if (!kids) return `${open}${oneLine ? " " : ""}/>`;
    return `${open}>\n${kids.map((k) => `${pad(ind + 2)}${k}`).join("\n")}\n${pad(ind)}</${name}>`;
  }

  private attr(k: string, v: unknown, ind: number): string {
    if (k === "bind" && isPlain(v)) return `${k}={${this.lit(v, ind, (_, p) => (typeof p === "string" ? this.path(p) : undefined))}}`;
    if (k === "when") return `${k}={${this.when(v, ind)}}`;
    if (k === "each" && typeof v === "string") {
      const h = this.handle(v);
      return h ? `${k}={${h}}` : `${k}=${attrString(v)}`;
    }
    if (k === "args" && isPlain(v)) return `${k}={${this.lit(v, ind, (_, a) => (typeof a === "string" ? this.arg(a) : undefined))}}`;
    if (typeof v === "string") {
      const t = this.text(v);
      return t.startsWith("`") ? `${k}={${t}}` : `${k}=${attrString(v)}`;
    }
    return `${k}={${this.lit(v, ind, undefined, true)}}`;
  }

  private when(w: unknown, ind: number): string {
    if (!isPlain(w)) return this.lit(w, ind);
    return this.lit(w, ind, (k, v, i) => {
      if (k === "path" && typeof v === "string") return this.path(v);
      if ((k === "all" || k === "any") && Array.isArray(v)) return this.list(v.map((x) => this.when(x, i + 2)), i);
      if (k === "not") return this.when(v, i);
      return undefined;
    });
  }

  /** A path position (`bind`, `when.path`): a handle when the head is a local, else the string. */
  private path(p: string): string {
    return this.handle(p) ?? quote(p);
  }

  /** A `use` argument: exactly one `{{expr}}` keeps its JSON type: a handle or `ref(…)`. */
  private arg(s: string): string {
    const m = /^\{\{([^{}]*)\}\}$/.exec(s);
    if (m) {
      const h = this.handle(m[1]);
      if (h) return h;
      if (/^(data|state|env|t|locale|instance)(\.|$)/.test(m[1]) && !this.shadowed(m[1].split(".")[0])) {
        this.used.add("ref");
        return `${this.ref}(${quote(m[1])})`;
      }
    }
    return this.text(s);
  }

  private shadowed(head: string): boolean {
    return this.scopes.some((s) => s.name === head);
  }

  /** A string: a template literal when it holds placeholders of locals, else a string literal. */
  private text(s: string): string {
    const parts = this.split(s);
    if (parts.every((p) => typeof p === "string")) return quote(s);
    const body = parts.map((p) => (typeof p === "string" ? quote(p).slice(1, -1).replace(/`/g, "\\`").replace(/\$\{/g, "\\${") : `\${${p.expr}}`)).join("");
    return `\`${body}\``;
  }

  /** Text children: JSX text where it is safe, `{"…"}` otherwise, `{handle}` for locals. */
  private textChildren(s: string): string {
    const parts = this.split(s);
    return parts
      .map((p, i) => (typeof p !== "string" ? `{${p.expr}}` : jsxTextSafe(p, i > 0, i < parts.length - 1) ? p : `{${quote(p)}}`))
      .join("");
  }

  /** `s` cut at placeholders of locals. */
  private split(s: string): (string | { expr: string })[] {
    const out: (string | { expr: string })[] = [];
    let from = 0;
    for (const m of s.matchAll(PLACEHOLDER)) {
      const h = this.handle(m[1]);
      if (!h) continue;
      if (m.index! > from) out.push(s.slice(from, m.index));
      out.push({ expr: h });
      from = m.index! + m[0].length;
    }
    if (from < s.length || out.length === 0) out.push(s.slice(from));
    return out;
  }

  /** The handle expression of a path whose head is a local (`task.title` → `task.title`). */
  private handle(p: string): string | null {
    const [head, ...segs] = p.split(".");
    if (segs.some((s) => s === "")) return null;
    if (head === "index") {
      if (segs.length || this.scopes.some((s) => s.name === "index")) return null;
      const s = [...this.scopes].reverse().find((x) => x.kind === "repeat");
      if (!s?.index) return null;
      s.usedIndex = true;
      return s.index;
    }
    const s = [...this.scopes].reverse().find((x) => x.name === head);
    if (!s?.param) return null;
    s.usedItem = true;
    return s.param + segs.map((g) => (/^(0|[1-9]\d{0,8})$/.test(g) ? `[${g}]` : IDENT.test(g) && g !== "__proto__" ? `.${g}` : `[${quote(g)}]`)).join("");
  }

  // ── Values ─────────────────────────────────────────────────────────────────────────

  /** Options of `config()`: `entries` / `fallback` layouts print as JSX. */
  private option(k: string, v: unknown, ind: number): string {
    const layouts = (o: unknown, i: number) =>
      isPlain(o) ? this.lit(o, i, (lk, lv, li) => (LAYOUTS.includes(lk) && isPlain(lv) ? this.layout(lv, li) : undefined)) : this.lit(o, i);
    if (k === "entries" && Array.isArray(v)) return this.list(v.map((e) => layouts(e, ind + 2)), ind);
    if (k === "fallback") return layouts(v, ind);
    return this.lit(v, ind);
  }

  /**
   * A JSON value as a JS literal. `field` may print an object field itself; `texts` turns
   * strings with placeholders of locals into template literals (props, not paths).
   */
  private lit(v: unknown, ind: number, field?: (k: string, v: unknown, ind: number) => string | undefined, texts = false): string {
    if (typeof v === "string") return texts ? this.text(v) : quote(v);
    if (typeof v === "number") return num(v);
    if (v === null || typeof v !== "object") return quote(v);
    if (Array.isArray(v)) return this.list(v.map((x) => this.lit(x, ind + 2, undefined, texts)), ind);
    const items = Object.entries(v).map(([k, x]) => `${propKey(k)}: ${field?.(k, x, ind + 2) ?? this.lit(x, ind + 2, undefined, texts)}`);
    if (!items.length) return "{}";
    const flat = `{ ${items.join(", ")} }`;
    if (!flat.includes("\n") && ind + flat.length <= WIDTH) return flat;
    return `{\n${items.map((i) => `${pad(ind + 2)}${i},`).join("\n")}\n${pad(ind)}}`;
  }

  private list(items: string[], ind: number): string {
    if (!items.length) return "[]";
    const flat = `[${items.join(", ")}]`;
    if (!flat.includes("\n") && ind + flat.length <= WIDTH) return flat;
    return `[\n${items.map((i) => `${pad(ind + 2)}${i},`).join("\n")}\n${pad(ind)}]`;
  }
}

const indent = (lines: string[], n: number) => lines.map((l) => l.replace(/^/gm, pad(n))).join("\n");

/** JSX text keeps `s` as is: no `{}<>&`, nothing `UNSAFE`, and no whitespace at an end that
 *  may meet a line break (the compiler trims it there). */
function jsxTextSafe(s: string, after: boolean, before: boolean): boolean {
  return s !== "" && !/[{}<>&]/.test(s) && !UNSAFE.test(s) && (after || !/^\s/.test(s)) && (before || !/\s$/.test(s));
}

function attrString(s: string): string {
  return /["&\\]/.test(s) || UNSAFE.test(s) ? `{${quote(s)}}` : `"${s}"`;
}

// ── Template argument types ─────────────────────────────────────────────────────────

/** Template name → the TS type of its arguments, from every `use` of it: literal values by
 *  their JSON type, `{{path}}` by the value at the path in `data` / `state` / a loop item. */
function argTypes(config: Obj): Map<string, string> {
  const sites = new Map<string, Obj[]>();
  const valueAt = (p: string, scopes: Map<string, unknown>): { ok: boolean; v?: unknown } => {
    const [head, ...segs] = p.split(".");
    let cur: unknown = scopes.has(head) ? scopes.get(head) : head === "data" ? config.data : head === "state" ? config.state : undefined;
    if (cur === undefined) return { ok: false };
    for (const s of segs) {
      if (cur === null || typeof cur !== "object" || !Object.prototype.hasOwnProperty.call(cur, s)) return { ok: false };
      cur = (cur as Obj)[s];
    }
    return { ok: true, v: cur };
  };
  const argType = (v: unknown, scopes: Map<string, unknown>): string => {
    if (typeof v !== "string") return tsType(v);
    const m = /^\{\{([^{}]*)\}\}$/.exec(v);
    if (!m) return "string";
    const at = valueAt(m[1], scopes);
    if (at.ok) return tsType(at.v);
    return /^(t\.|locale$|instance$)/.test(m[1]) || m[1] === "index" ? (m[1] === "index" ? "number" : "string") : "unknown";
  };
  const walk = (n: unknown, scopes: Map<string, unknown>): void => {
    if (Array.isArray(n)) return n.forEach((x) => walk(x, scopes));
    if (!isPlain(n)) return;
    if (n.type === "use" && typeof n.template === "string") {
      const args = isPlain(n.args) ? n.args : {};
      const typed = Object.fromEntries(Object.entries(args).map(([k, v]) => [k, argType(v, scopes)]));
      sites.set(n.template, [...(sites.get(n.template) ?? []), typed]);
    }
    if (n.type === "repeat" && typeof n.each === "string") {
      const arr = valueAt(n.each, scopes);
      const inner = new Map(scopes);
      inner.set(typeof n.as === "string" && n.as ? n.as : "item", Array.isArray(arr.v) ? arr.v[0] : undefined);
      Object.entries(n).forEach(([k, v]) => walk(v, k === "template" ? inner : scopes));
      return;
    }
    Object.values(n).forEach((v) => walk(v, scopes));
  };
  walk(config, new Map());
  const out = new Map<string, string>();
  for (const [name, list] of sites) {
    const keys = [...new Set(list.flatMap((o) => Object.keys(o)))];
    const fields = keys.map((k) => {
      const types = [...new Set(list.filter((o) => k in o).map((o) => o[k] as string))];
      const t = types.includes("unknown") ? "unknown" : types.join(" | ");
      return `${propKey(k)}${list.every((o) => k in o) ? "" : "?"}: ${t}`;
    });
    out.set(name, fields.length ? `{ ${fields.join("; ")} }` : "{}");
  }
  return out;
}

/** The TS type of a JSON value. */
function tsType(v: unknown): string {
  if (v === undefined) return "unknown";
  if (v === null) return "null";
  if (typeof v !== "object") return typeof v;
  if (Array.isArray(v)) {
    const items = [...new Set(v.map(tsType))];
    return items.length === 0 ? "unknown[]" : items.length === 1 ? `${items[0]}[]` : `(${items.join(" | ")})[]`;
  }
  const fields = Object.entries(v).map(([k, x]) => `${propKey(k)}: ${tsType(x)}`);
  return fields.length ? `{ ${fields.join("; ")} }` : "{}";
}
