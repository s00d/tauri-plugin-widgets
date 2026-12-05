// Port of the desktop activity rules the island page needs at render time (ADR 0012):
// `resolve_activity_with` (src/models/activity.rs), `ActivityContent::effective_layout`
// and the island region defaults. Checked against tests/fixtures/activity-template/*.json
// by the Rust test (tests/it/story_activity_template_env.rs) and
// tests/unit/corpus_activity_template.test.ts.
import type { ElNode } from "./types";
import { resolveConfig, type ResolveContext } from "./resolve";

/* eslint-disable @typescript-eslint/no-explicit-any */
type Json = any;
/** A request / resolved content (Rust `ActivityContent`, camelCase wire names). */
export type Activity = Record<string, Json> & { id: string };

/** Keys of a template that set its resolution scope and are never part of the content. */
const SCOPE_KEYS = ["strings", "templates", "defaultLocale"];

function isObject(v: Json): v is Record<string, Json> {
  return v !== null && typeof v === "object" && !Array.isArray(v);
}

/** Rust `resolve_fields`: element roots (objects with a `type`) like a family root, every
 *  other value like any value in a layout, in the template's own scope. */
function resolveFields(template: Record<string, Json>, ctx: ResolveContext): Record<string, Json> {
  const scope: Record<string, Json> = {};
  for (const k of SCOPE_KEYS) if (k in template) scope[k] = template[k];
  const out: Record<string, Json> = {};
  for (const k of Object.keys(template)) {
    if (SCOPE_KEYS.includes(k)) continue;
    const v = template[k];
    if (isObject(v) && "type" in v) {
      // A family root of a config with only that family: `when` / `use` / `repeat` apply.
      const r = resolveConfig({ ...scope, small: v }, ctx).small;
      if (r !== undefined) out[k] = r;
    } else {
      // Inside a plain element, a value is walked like any layout value.
      out[k] = resolveConfig({ ...scope, small: { type: "_", v } }, ctx).small.v;
    }
  }
  return out;
}

/** The request with its stored template applied: the template is resolved with the
 *  request's `data` and `ctx` (time, locale, `env`), then the request's own fields win (a
 *  blank title takes the template's; `template` and `data` stay out). Without a template
 *  the request is the content. */
export function resolveActivity(request: Activity, template: Json, ctx: ResolveContext): Activity {
  if (typeof request.template !== "string" || !isObject(template)) return request;
  const out = resolveFields(template, { ...ctx, data: request.data });
  for (const k of Object.keys(request)) {
    const v = request[k];
    const blankTitle = k === "title" && typeof v === "string" && v.trim() === "";
    if (!(blankTitle || k === "template" || k === "data") && v !== undefined && v !== null) out[k] = v;
  }
  if (!("title" in out)) out.title = "";
  return out as Activity;
}

/** `YYYY-MM-DDTHH:MM:SSZ` for Unix ms (the timer element takes ISO-8601). */
export function iso8601(ms: number): string {
  return new Date(ms).toISOString().replace(/\.\d{3}Z$/, "Z");
}

/** `layout`, or one built from the plain fields: icon + title, body, timer, progress,
 *  buttons (Rust `ActivityContent::effective_layout`). */
export function effectiveLayout(c: Activity): ElNode {
  if (isObject(c.layout)) return c.layout as ElNode;
  const tint = typeof c.tint === "string" ? c.tint : undefined;
  const head: ElNode[] = [];
  if (typeof c.icon === "string") head.push(withColor({ type: "image", systemName: c.icon, size: 18 }, tint));
  head.push({ type: "text", content: c.title ?? "", fontSize: 15, fontWeight: "semibold", lineLimit: 1 });
  const timer: [number, string] | null =
    typeof c.endsAt === "number" ? [c.endsAt, "down"] : typeof c.startedAt === "number" ? [c.startedAt, "up"] : null;
  if (timer) {
    head.push({ type: "spacer" });
    head.push({ type: "timer", targetDate: iso8601(timer[0]), counting: timer[1], fontSize: 15 });
  }
  const rows: ElNode[] = [{ type: "hstack", children: head, spacing: 8 }];
  if (typeof c.body === "string") rows.push({ type: "text", content: c.body, fontSize: 13, lineLimit: 2 });
  if (typeof c.progress === "number") rows.push(withTint({ type: "progress", value: c.progress, total: 1 }, tint));
  if (Array.isArray(c.actions) && c.actions.length) {
    rows.push({
      type: "hstack",
      children: c.actions.map((a: Json) => {
        const b: ElNode = { type: "button", label: a.label };
        if (typeof a.url !== "string") b.action = a.id;
        else b.url = a.url;
        if (typeof a.systemName === "string") b.systemName = a.systemName;
        return b;
      }),
      spacing: 8,
    });
  }
  return { type: "vstack", children: rows, spacing: 6, alignment: "leading", padding: 12 };
}

function withColor(el: ElNode, color: string | undefined): ElNode {
  if (color !== undefined) el.color = color;
  return el;
}

function withTint(el: ElNode, tint: string | undefined): ElNode {
  if (tint !== undefined) el.tint = tint;
  return el;
}

/** The island's regions for one activity, with the iOS defaults (`TauriLiveActivity`). */
export type Regions = {
  compactLeading?: ElNode | null;
  compactTrailing?: ElNode | null;
  minimal?: ElNode | null;
  leading?: ElNode | null;
  trailing?: ElNode | null;
  center?: ElNode | null;
  bottom: ElNode;
};

/** Compact leading / minimal = icon, compact trailing = countdown or progress %, expanded
 *  leading / trailing / center only when given, bottom = the layout. */
export function regions(c: Activity): Regions {
  const tint = typeof c.tint === "string" ? c.tint : undefined;
  const icon = withColor({ type: "image", systemName: typeof c.icon === "string" ? c.icon : "circle.fill", size: 15 }, tint);
  let status: ElNode | null = null;
  if (typeof c.endsAt === "number") {
    // `4:52`, not `00:04:52`: the compact side is narrow.
    status = withColor(
      { type: "timer", targetDate: iso8601(c.endsAt), counting: "down", showHours: false, fontSize: 13, fontWeight: "semibold" },
      tint,
    );
  } else if (typeof c.progress === "number") {
    status = withColor(
      {
        type: "text",
        content: `${Math.round(c.progress * 100)}%`,
        fontSize: 13,
        fontWeight: "semibold",
        monospacedDigit: true,
        lineLimit: 1,
      },
      tint,
    );
  }
  const given = (v: Json): ElNode | null => (isObject(v) ? (v as ElNode) : null);
  return {
    compactLeading: given(c.compactLeading) ?? icon,
    compactTrailing: given(c.compactTrailing) ?? status,
    minimal: given(c.minimal) ?? icon,
    leading: given(c.islandLeading),
    trailing: given(c.islandTrailing),
    center: given(c.islandCenter),
    bottom: effectiveLayout(c),
  };
}
