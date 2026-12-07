// Port of `src/resolve.rs`: scheduled entries and `{{…}}` placeholders. Checked against
// the same fixtures (`tests/fixtures/resolve/*.json`) as the Rust, Swift and Kotlin ports.

import {
  DEFAULT_REFRESH_MINUTES,
  MAX_REFRESH_MINUTES,
  MAX_REPEAT,
  MAX_SOURCE_BYTES,
  MAX_TEMPLATE_DEPTH,
  MIN_REFRESH_MINUTES,
} from "./generated/limits";

export { DEFAULT_REFRESH_MINUTES, MAX_SOURCE_BYTES };

/* eslint-disable @typescript-eslint/no-explicit-any */
type Json = any;

export type ResolveContext = {
  /** Unix ms. */
  nowMs: number;
  /** BCP-47 or ICU tag. */
  locale: string;
  instance?: string | null;
  /** Data layers already merged with {@link mergeData}. */
  data?: Json;
  /** Local state already merged: config `state`, `state:{id}`, `state:{id}#{instance}`. */
  state?: Json;
  /** What the renderer knows about the surface (contract v4): `isStale`, `isFullscreen`,
   *  `family`, `platform`. Read-only. */
  env?: Json;
  /** The system asks for a preview (picker, gallery, pin dialog, CLI `preview`):
   *  `config.preview` becomes the top data layer. Never set for a placed widget. */
  isPreview?: boolean;
};

const FAMILIES = ["small", "medium", "large", "extraLarge", "extraLargePortrait", "accessory"] as const;

/** A whole number of the contract: 0 to 2^53 - 1 (`Number.MAX_SAFE_INTEGER`), ADR 0001. */
function isWhole(v: Json): v is number {
  return Number.isSafeInteger(v) && v >= 0;
}

function entries(config: Json): Array<[number, Json]> {
  const list = config && Array.isArray(config.entries) ? config.entries : [];
  const out: Array<[number, Json]> = [];
  for (const e of list) {
    if (e && isWhole(e.at)) out.push([e.at, e]);
  }
  return out;
}

function present(v: Json): boolean {
  return v !== undefined && v !== null;
}

/** The active entry: the last with `at <= now`, or null. */
function activeEntry(config: Json, nowMs: number): Json {
  let active: Json = null;
  let activeAt = -1;
  for (const [at, e] of entries(config)) {
    // `>=` keeps the last of equal `at`s, like Rust's `max_by_key`.
    if (at <= nowMs && at >= activeAt) {
      active = e;
      activeAt = at;
    }
  }
  return active;
}

/** What `{{entry.…}}` reads (contract v5): the active entry's `values`, else (no entry
 *  active) the config's top-level `values`. Whole, never merged. */
export function entryValues(config: Json, nowMs: number): Json {
  const active = activeEntry(config, nowMs);
  const v = active ? active.values : isObject(config) ? config.values : undefined;
  return present(v) ? v : undefined;
}

/** Base layouts with the active entry (last `at <= now`) applied. */
export function activeLayouts(config: Json, nowMs: number): Record<string, Json> {
  const out: Record<string, Json> = {};
  for (const f of FAMILIES) if (config && present(config[f])) out[f] = config[f];
  const active = activeEntry(config, nowMs);
  if (active) for (const f of FAMILIES) if (present(active[f])) out[f] = active[f];
  return out;
}

/** First entry `at` after now, or null. */
export function nextChangeMs(config: Json, nowMs: number): number | null {
  let next: number | null = null;
  for (const [at] of entries(config)) if (at > nowMs && (next === null || at < next)) next = at;
  return next;
}

/** Shallow merge; later layers win per top-level key; a non-object replaces all before it. */
export function mergeData(layers: Json[]): Json {
  let out: Json = undefined;
  for (const layer of layers) {
    if (layer === undefined || layer === null) continue;
    if (isObject(out) && isObject(layer)) out = Object.assign({}, out, layer);
    else out = isObject(layer) ? Object.assign({}, layer) : layer;
  }
  return out;
}

function isObject(v: Json): boolean {
  return v !== null && typeof v === "object" && !Array.isArray(v);
}

/** Lower case, `_` → `-`, Unicode / private-use extensions (`-u-…`, `-x-…`) dropped. */
function normalizeLocale(tag: string): string {
  const t = tag.trim().replace(/_/g, "-").toLowerCase();
  const cuts = ["-u-", "-x-"].map((m) => t.indexOf(m)).filter((i) => i >= 0);
  return cuts.length ? t.slice(0, Math.min(...cuts)) : t;
}

/** `zh-hant-tw` → `zh-tw`: the tag without a 4-letter script subtag. */
function languageRegion(tag: string): string {
  return tag
    .split("-")
    .filter((p, i) => !(i === 1 && /^[a-z]{4}$/.test(p)))
    .join("-");
}

function language(tag: string): string {
  return tag.split("-")[0];
}

/** `strings` table name for a locale (same fallback chain as Rust). */
export function pickLocaleTable(config: Json, locale: string): string | null {
  const tables = config && isObject(config.strings) ? config.strings : null;
  if (!tables) return null;
  const keys = Object.keys(tables).sort();
  if (keys.length === 0) return null;
  const find = (pred: (k: string) => boolean) => keys.find((k) => pred(normalizeLocale(k))) ?? null;
  const want = normalizeLocale(locale || "");
  if (want) {
    const lang = language(want);
    const lr = languageRegion(want);
    const hit =
      find((k) => k === want) ??
      find((k) => languageRegion(k) === lr) ??
      find((k) => k === lang) ??
      find((k) => language(k) === lang);
    if (hit) return hit;
  }
  if (typeof config.defaultLocale === "string") {
    const def = normalizeLocale(config.defaultLocale);
    const hit = find((k) => k === def);
    if (hit) return hit;
  }
  return find((k) => k === "en") ?? keys[0];
}

function lookupPath(root: Json, path: string): Json {
  if (path === "") return root;
  let cur = root;
  for (const seg of path.split(".")) {
    if (Array.isArray(cur)) {
      if (!/^\d+$/.test(seg)) return undefined;
      cur = cur[Number(seg)];
    } else if (isObject(cur)) {
      cur = Object.prototype.hasOwnProperty.call(cur, seg) ? cur[seg] : undefined;
    } else return undefined;
  }
  return cur;
}

function valueText(v: Json): string {
  if (v === undefined || v === null) return "";
  if (typeof v === "string") return v;
  return jsonText(v);
}

/** The one JSON text every port writes for `{{data.obj}}`: keys sorted by UTF-16 code units
 *  (the default sort), numbers and strings as JSON.stringify writes them, no spaces. */
function jsonText(v: Json): string {
  if (Array.isArray(v)) return "[" + v.map(jsonText).join(",") + "]";
  if (isObject(v)) {
    return "{" + Object.keys(v).sort().map((k) => JSON.stringify(k) + ":" + jsonText(v[k])).join(",") + "}";
  }
  return JSON.stringify(v ?? null);
}

/** Renderer contract version: a config with `requires.resolve` above it shows `fallback`. */
export const CONTRACT_VERSION = 5;
/* Hard caps (generated from src/limits.rs): items per `repeat` (MAX_REPEAT), nested `use`
   depth (MAX_TEMPLATE_DEPTH). */

type Scope = {
  strings: Json;
  fallback: Json;
  ctx: ResolveContext;
  /** Root `entry` (contract v5, {@link entryValues}). */
  entry: Json;
  templates: Json;
  /** Loop / template variables, innermost last (`task`, `arg`, …). */
  locals: Array<[string, Json]>;
  /** Index of the innermost `repeat`, if any. */
  index: number | null;
  depth: number;
  /** Inside a tap field ({@link TAP_FIELDS}): `{{state.…}}` is kept for the tap ({@link fillTap}). */
  tapField?: boolean;
};

/** Fields a tap sends: their `{{state.…}}` placeholders are filled at the tap, not when drawn. */
export const TAP_FIELDS = ["set", "action", "payload"];

function child(scope: Scope, name: string, value: Json, index?: number): Scope {
  return {
    ...scope,
    locals: [...scope.locals, [name, value]],
    index: index === undefined ? scope.index : index,
  };
}

/** A local variable by name, innermost first. */
function local(scope: Scope, name: string): { found: boolean; value: Json } {
  for (let i = scope.locals.length - 1; i >= 0; i--) {
    if (scope.locals[i][0] === name) return { found: true, value: scope.locals[i][1] };
  }
  return { found: false, value: undefined };
}

/** Typed value of an expression (`data.a`, `task.x`, `arg.p`, `index`, `locale`, `t.k`);
 *  undefined when missing. */
function lookupExpr(scope: Scope, raw: string): Json {
  const expr = raw.trim();
  // Loop / template variables shadow the built-in roots (`t`, `data`, …).
  const dot0 = expr.indexOf(".");
  const l0 = local(scope, dot0 < 0 ? expr : expr.slice(0, dot0));
  if (l0.found) return lookupPath(l0.value, dot0 < 0 ? "" : expr.slice(dot0 + 1));
  if (expr === "index") return scope.index === null ? undefined : scope.index;
  if (expr === "locale") return scope.ctx.locale;
  if (expr === "instance") return scope.ctx.instance || "";
  if (expr.startsWith("t.")) {
    const key = expr.slice(2);
    for (const table of [scope.strings, scope.fallback]) {
      if (isObject(table) && Object.prototype.hasOwnProperty.call(table, key)) return table[key];
    }
    return undefined;
  }
  if (expr === "data" || expr.startsWith("data.")) return lookupPath(scope.ctx.data, expr.slice(5));
  if (expr === "state" || expr.startsWith("state.")) return lookupPath(scope.ctx.state, expr.slice(6));
  if (expr === "env" || expr.startsWith("env.")) return lookupPath(scope.ctx.env, expr.slice(4));
  if (expr === "entry" || expr.startsWith("entry.")) return lookupPath(scope.entry, expr.slice(6));
  return undefined;
}

const TYPED_ROOTS = ["data", "state", "env", "entry"];

/** `data…` / `state…` / `env…` / `entry…`: roots whose values keep their JSON type. */
function isDataRoot(expr: string): boolean {
  return TYPED_ROOTS.some((r) => expr === r || expr.startsWith(r + "."));
}

function placeholder(scope: Scope, raw: string): string {
  const expr = raw.trim();
  const d0 = expr.indexOf(".");
  if (local(scope, d0 < 0 ? expr : expr.slice(0, d0)).found) return valueText(lookupExpr(scope, expr));
  if (expr.startsWith("t.")) {
    const v = lookupExpr(scope, expr);
    return v === undefined ? expr.slice(2) : valueText(v);
  }
  const dot = expr.indexOf(".");
  const head = dot < 0 ? expr : expr.slice(0, dot);
  const known =
    expr === "locale" || expr === "instance" || isDataRoot(expr) ||
    (expr === "index" && scope.index !== null) || local(scope, head).found;
  // `{{state.…}}` in a tap field: kept for the tap, which fills it from the stored state.
  const deferred = scope.tapField && (expr === "state" || expr.startsWith("state."));
  if (!known || deferred) return "{{" + expr + "}}";
  return valueText(lookupExpr(scope, expr));
}

/** Tap time: fill the `{{state.…}}` placeholders resolve kept in a tap field from the
 *  placement's merged state right before this tap, so a second tap before the widget redraws
 *  builds on the first one's result. Strings inside objects and arrays are filled; other
 *  placeholders and values pass through; a missing key fills empty. */
export function fillTap(v: Json, state: Json): Json {
  v = pickVariant(v, state);
  if (typeof v === "string") {
    if (!v.includes("{{")) return v;
    const scope = scopeFor(null, { nowMs: 0, locale: "", state });
    let out = "";
    let rest = v;
    for (;;) {
      const start = rest.indexOf("{{");
      if (start < 0) break;
      const end = rest.indexOf("}}", start + 2);
      if (end < 0) break;
      const expr = rest.slice(start + 2, end).trim();
      out += rest.slice(0, start) + (expr === "state" || expr.startsWith("state.") ? placeholder(scope, expr) : rest.slice(start, end + 2));
      rest = rest.slice(end + 2);
    }
    return out + rest;
  }
  if (Array.isArray(v)) return v.map((x) => fillTap(x, state));
  if (isObject(v)) {
    const o: Record<string, Json> = {};
    for (const k of Object.keys(v)) o[k] = fillTap(v[k], state);
    return o;
  }
  return v;
}

/** Key in a drawn `set` holding the tap variants of a `when` group ({@link expandAll}). */
export const VARIANTS_KEY = "__variants__";

/** Tap time: a tap whose `set` holds {@link VARIANTS_KEY} takes the tap fields of the first
 *  variant whose `when` holds on `state` now, or none when none does; other keys stay. */
function pickVariant(v: Json, state: Json): Json {
  if (!isObject(v) || !isObject(v.set) || !Array.isArray(v.set[VARIANTS_KEY])) return v;
  const scope = scopeFor(null, { nowMs: 0, locale: "", state });
  const hit = v.set[VARIANTS_KEY].find((x: Json) => isObject(x) && evalWhen(scope, x.when));
  const out: Record<string, Json> = {};
  for (const k of Object.keys(v)) if (!TAP_FIELDS.includes(k)) out[k] = v[k];
  if (hit) for (const k of TAP_FIELDS) if (k in hit) out[k] = hit[k];
  return out;
}

/** `when` with every test that is not on `state` decided now: `{all: []}` (true) or
 *  `{any: []}` (false), so the tap can re-check it against the state alone. */
function freezeWhen(scope: Scope, c: Json): Json {
  if (!isObject(c)) return c;
  if (Array.isArray(c.all)) return { all: c.all.map((x: Json) => freezeWhen(scope, x)) };
  if (Array.isArray(c.any)) return { any: c.any.map((x: Json) => freezeWhen(scope, x)) };
  if ("not" in c) return { not: freezeWhen(scope, c.not) };
  if (typeof c.path === "string" && !local(scope, "state").found) {
    const p = c.path.trim();
    if (p === "state" || p.startsWith("state.")) return c;
  }
  return evalWhen(scope, c) ? { all: [] } : { any: [] };
}

/** An array's elements. Consecutive siblings with `when`, the same `type` and the same
 *  `label` (two or more, one with a tap field) are variants of one slot: each drawn one's tap carries them all in `set`
 *  ({@link VARIANTS_KEY}), self first, so a tap before the redraw acts as the variant the
 *  state shows now ({@link pickVariant}). */
function expandAll(scope: Scope, items: Json[]): Json[] {
  const out: Json[] = [];
  for (let i = 0; i < items.length; ) {
    let j = i;
    const head = items[i];
    const sameSlot = (x: Json) =>
      isObject(x) && "when" in x && x.type !== "repeat" && x.type !== "use" && x.type === head.type && x.label === head.label;
    while (j < items.length && sameSlot(items[j])) j++;
    const run = items.slice(i, j);
    if (run.length < 2 || !run.some((m) => TAP_FIELDS.some((k) => k in m))) {
      out.push(...expand(scope, items[i]));
      i++;
      continue;
    }
    const tapScope = { ...scope, tapField: true };
    const variants = run.map((m) => {
      const v: Record<string, Json> = { when: freezeWhen(scope, m.when) };
      for (const k of TAP_FIELDS) if (k in m) v[k] = walk(tapScope, m[k]);
      return v;
    });
    run.forEach((m, n) => {
      const mine = [variants[n], ...variants.filter((_, x) => x !== n)];
      for (const o of expand(scope, m)) {
        if (isObject(o) && TAP_FIELDS.some((k) => k in m)) {
          delete o.action;
          delete o.payload;
          o.set = { [VARIANTS_KEY]: mine };
        }
        out.push(o);
      }
    });
    i = j;
  }
  return out;
}

function interpolateWith(scope: Scope, s: string): string {
  let out = "";
  let rest = s;
  for (;;) {
    const start = rest.indexOf("{{");
    if (start < 0) break;
    const end = rest.indexOf("}}", start + 2);
    if (end < 0) break;
    out += rest.slice(0, start) + placeholder(scope, rest.slice(start + 2, end));
    rest = rest.slice(end + 2);
  }
  return out + rest;
}

function isNum(v: Json): boolean {
  return typeof v === "number" && Number.isFinite(v);
}

function deepEqual(a: Json, b: Json): boolean {
  if (isNum(a) && isNum(b)) return a === b;
  return JSON.stringify(canon(a)) === JSON.stringify(canon(b));
}

function canon(v: Json): Json {
  if (Array.isArray(v)) return v.map(canon);
  if (isObject(v)) {
    const o: Record<string, Json> = {};
    for (const k of Object.keys(v).sort()) o[k] = canon(v[k]);
    return o;
  }
  return v;
}

function truthy(v: Json): boolean {
  if (v === undefined || v === null || v === false || v === 0 || v === "") return false;
  if (Array.isArray(v)) return v.length > 0;
  return true;
}

/** Structured condition: `{path, eq|ne|gt|gte|lt|lte|exists|in}` (all given ops must hold),
 *  `{all:[…]}`, `{any:[…]}`, `{not:{…}}`; a bare `{path}` tests truthiness. Missing values
 *  are false (so true under `not`); ordering needs two numbers; a bad shape is false. */
export function evalWhen(scope: Scope, cond: Json): boolean {
  if (!isObject(cond)) return false;
  if (Array.isArray(cond.all)) return cond.all.every((c: Json) => evalWhen(scope, c));
  if (Array.isArray(cond.any)) return cond.any.some((c: Json) => evalWhen(scope, c));
  if ("not" in cond) return !evalWhen(scope, cond.not);
  if (typeof cond.path !== "string") return false;
  const v = lookupExpr(scope, cond.path);
  const has = v !== undefined && v !== null;
  const ops = ["eq", "ne", "gt", "gte", "lt", "lte", "exists", "in"].filter((k) => k in cond);
  if (ops.length === 0) return truthy(v);
  return ops.every((op) => {
    const x = cond[op];
    switch (op) {
      case "exists":
        return has === (x === true);
      case "eq":
        return has && deepEqual(v, x);
      case "ne":
        return has && !deepEqual(v, x);
      case "in":
        return has && Array.isArray(x) && x.some((y: Json) => deepEqual(v, y));
      default: {
        if (!isNum(v) || !isNum(x)) return false;
        if (op === "gt") return v > x;
        if (op === "gte") return v >= x;
        if (op === "lt") return v < x;
        return v <= x;
      }
    }
  });
}

/** One array element → zero or more elements (`repeat` splices, `when` drops, `use`
 *  expands). */
function expand(scope: Scope, el: Json): Json[] {
  if (!isObject(el)) return [walk(scope, el)];
  if (el.type === "repeat") {
    if ("when" in el && !evalWhen(scope, el.when)) return [];
    const items = typeof el.each === "string" ? lookupExpr(scope, el.each) : undefined;
    if (!Array.isArray(items) || !isObject(el.template)) return [];
    const name = typeof el.as === "string" && el.as ? el.as : "item";
    const lim = isWhole(el.limit) ? Math.min(el.limit, MAX_REPEAT) : MAX_REPEAT;
    const out: Json[] = [];
    for (let i = 0; i < Math.min(items.length, lim); i++) {
      out.push(...expand(child(scope, name, items[i], i), el.template));
    }
    return out;
  }
  if (el.type === "use") {
    if ("when" in el && !evalWhen(scope, el.when)) return [];
    const tpl = isObject(scope.templates) && typeof el.template === "string" ? scope.templates[el.template] : undefined;
    if (!isObject(tpl) || scope.depth >= MAX_TEMPLATE_DEPTH) return [];
    const args: Record<string, Json> = {};
    if (isObject(el.args)) {
      for (const k of Object.keys(el.args)) args[k] = argValue(scope, el.args[k]);
    }
    // Keys on the `use` element override the template root (instance wins).
    const root: Record<string, Json> = { ...tpl };
    for (const k of Object.keys(el)) if (!["type", "template", "args", "when"].includes(k)) root[k] = el[k];
    const inner = child({ ...scope, depth: scope.depth + 1 }, "arg", args);
    return expand(inner, root);
  }
  if ("when" in el && !evalWhen(scope, el.when)) return [];
  return [walk(scope, el)];
}

/** An argument that is exactly one `{{expr}}` keeps the expression's JSON type. */
function argValue(scope: Scope, v: Json): Json {
  if (typeof v !== "string") return v;
  // Like Rust: strip `{{` / `}}`, and the inside holds neither `{{` nor `}}` (a lone brace
  // is fine).
  if (v.length >= 4 && v.startsWith("{{") && v.endsWith("}}")) {
    const inner = v.slice(2, -2);
    if (!inner.includes("{{") && !inner.includes("}}")) {
      const val = lookupExpr(scope, inner);
      return val === undefined ? "" : val;
    }
  }
  return interpolateWith(scope, v);
}

function walk(scope: Scope, v: Json): Json {
  if (typeof v === "string") return v.includes("{{") ? interpolateWith(scope, v) : v;
  if (Array.isArray(v)) return expandAll(scope, v);
  if (isObject(v)) {
    const o: Record<string, Json> = {};
    for (const k of Object.keys(v)) {
      if (k === "bind" || k === "when") continue;
      o[k] = walk(!scope.tapField && TAP_FIELDS.includes(k) ? { ...scope, tapField: true } : scope, v[k]);
    }
    if (isObject(v.bind)) {
      for (const field of Object.keys(v.bind)) {
        const expr = v.bind[field];
        if (typeof expr !== "string") continue;
        const val = bound(scope, expr);
        if (val !== undefined) o[field] = val;
      }
    }
    return o;
  }
  return v;
}

/** `bind: {field: expr}`: data / loop / arg values keep their JSON type; other expressions
 *  render as text; a missing value keeps the literal (undefined). */
function bound(scope: Scope, raw: string): Json {
  const expr = raw.trim();
  const dot = expr.indexOf(".");
  const head = dot < 0 ? expr : expr.slice(0, dot);
  if (isDataRoot(expr) || local(scope, head).found || (expr === "index" && scope.index !== null)) {
    const v = lookupExpr(scope, expr);
    return v === null ? undefined : v;
  }
  return placeholder(scope, expr);
}

/** A family root: `use` / `repeat` / `when` apply there too (a dropped root is omitted). */
function walkRoot(scope: Scope, v: Json): Json {
  if (isObject(v) && v.type === "repeat") return { type: "vstack", children: expand(scope, v) };
  const out = expand(scope, v);
  return out.length ? out[0] : undefined;
}

function scopeFor(config: Json, ctx: ResolveContext): Scope {
  const t = pickLocaleTable(config, ctx.locale);
  const d = pickLocaleTable(config, "");
  return {
    strings: t !== null ? config.strings[t] : null,
    fallback: d !== null ? config.strings[d] : null,
    ctx,
    entry: entryValues(config, ctx.nowMs),
    templates: config && isObject(config.templates) ? config.templates : null,
    locals: [],
    index: null,
    depth: 0,
  };
}

/** Fill placeholders in one string. */
export function interpolate(config: Json, ctx: ResolveContext, s: string): string {
  return interpolateWith(scopeFor(config, ctx), s);
}

/** `requires.resolve` above {@link CONTRACT_VERSION}: the config this renderer can show. */
function effectiveConfig(config: Json): Json {
  const need = config && isObject(config.requires) ? config.requires.resolve : undefined;
  if (!(isWhole(need) && need > CONTRACT_VERSION)) return config;
  const fb = isObject(config.fallback)
    ? config.fallback
    : { small: { type: "text", content: "Update the app to show this widget" } };
  // The config's own `version` / `strings` / `defaultLocale` win over the fallback's.
  const out: Record<string, Json> = { ...fb };
  for (const k of ["version", "strings", "defaultLocale"]) if (k in config) out[k] = config[k];
  return out;
}

/** Active entry, then templates / repeat / when / placeholders / bind. Output: `version` +
 *  size families only. */
/** `ctx` with `config.preview` merged over its data when `ctx.isPreview` is set. */
function withPreview(config: Json, ctx: ResolveContext): ResolveContext {
  const layer = config?.preview;
  if (!ctx.isPreview || layer === undefined || layer === null) return ctx;
  return { ...ctx, data: mergeData([ctx.data, layer]) };
}

export function resolveConfig(config: Json, rawCtx: ResolveContext): Json {
  const ctx = withPreview(config, rawCtx);
  const cfg = effectiveConfig(config);
  const scope = scopeFor(cfg, ctx);
  const layouts = activeLayouts(cfg, ctx.nowMs);
  const out: Record<string, Json> = { version: cfg && present(cfg.version) ? cfg.version : 1 };
  for (const f of FAMILIES) {
    if (!(f in layouts)) continue;
    const r = walkRoot(scope, layouts[f]);
    if (r !== undefined) out[f] = r;
  }
  return out;
}

export type SourceRequest = {
  url: string;
  method: "GET" | "POST";
  headers: Record<string, string>;
  body: string | null;
  refreshMinutes: number;
};

/** `https://` anywhere; `http://` only to exactly `localhost` / `127.0.0.1` (development). */
export function sourceUrlAllowed(url: string): boolean {
  if (url.startsWith("https://")) return true;
  if (!url.startsWith("http://")) return false;
  const authority = url.slice(7).split(/[/?#]/)[0];
  if (authority.includes("@")) return false;
  const i = authority.indexOf(":");
  const host = i < 0 ? authority : authority.slice(0, i);
  const port = i < 0 ? "" : authority.slice(i + 1);
  return (host.toLowerCase() === "localhost" || host === "127.0.0.1") && /^\d*$/.test(port);
}

/** The fetch this config asks for, or null (only https://, plus localhost for development). */
export function sourceRequest(config: Json, ctx: ResolveContext): SourceRequest | null {
  const src = config && isObject(config.source) ? config.source : null;
  if (!src || typeof src.url !== "string") return null;
  const url = interpolate(config, ctx, src.url);
  if (!sourceUrlAllowed(url)) return null;
  const method = typeof src.method === "string" && src.method.toLowerCase() === "post" ? "POST" : "GET";
  const headers: Record<string, string> = {};
  if (isObject(src.headers)) {
    for (const k of Object.keys(src.headers)) {
      if (typeof src.headers[k] === "string") headers[k] = interpolate(config, ctx, src.headers[k]);
    }
  }
  const body = method === "POST" && typeof src.body === "string" ? interpolate(config, ctx, src.body) : null;
  const m = src.refreshMinutes;
  const refreshMinutes = isWhole(m) ? Math.min(MAX_REFRESH_MINUTES, Math.max(MIN_REFRESH_MINUTES, m)) : DEFAULT_REFRESH_MINUTES;
  return { url, method, headers, body, refreshMinutes };
}

// ─── Controls (ADR 0010) ─────────────────────────────────────────────────────

/** What a control shows (Rust `resolve::ControlDisplay`). */
export type ControlDisplay = {
  title: string;
  value: string | null;
  symbol: string;
  isOn: boolean | null;
  tint: Json | null;
};

const CONTROL_FIELDS = ["title", "valueLabel", "systemName", "systemNameOn", "tint", "isOn", "bind"];

/** Display of a control (`ControlConfig` JSON): placeholders and typed `bind` like a widget,
 *  then the toggle state picks the value label and the symbol. `ctx.data` / `ctx.state`
 *  arrive merged by the caller; `ctx.env.family` is `"control"`. Port of Rust
 *  `resolve::resolve_control` (corpus: tests/fixtures/controls). */
export function resolveControl(config: Json, ctx: ResolveContext): ControlDisplay {
  const fields: Record<string, Json> = {};
  for (const k of CONTROL_FIELDS) if (config && config[k] !== undefined) fields[k] = config[k];
  const r = walk(scopeFor(config, ctx), fields);
  const text = (k: string): string | null => (typeof r[k] === "string" ? r[k] : null);
  const isOn = config?.kind === "toggle" ? r.isOn === true : null;
  const label = r.valueLabel;
  const value =
    typeof label === "string"
      ? label
      : isObject(label) && typeof label[isOn === true ? "on" : "off"] === "string"
        ? label[isOn === true ? "on" : "off"]
        : null;
  const on = text("systemNameOn");
  const symbol = isOn === true && on ? on : (text("systemName") ?? "");
  const tint = r.tint === undefined || r.tint === null ? null : r.tint;
  return { title: text("title") ?? "", value, symbol, isOn, tint };
}
