import type { ColorString, WhenCondition, WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";

/** Shared pieces of the presets that change on their own (with the app closed), from
 *  demo data and the plugin's own mechanisms: timeline entries, timers, time-driven bars,
 *  local state taps. */

export const DAY = 86_400_000;

/** How far ahead a preset's timeline entries reach: it keeps moving this long with the app
 *  closed (WidgetKit takes the next 30 entries per reload, the Android alarm and the Windows
 *  Board provider step through them all). */
export const WINDOW_MS = 2 * 3_600_000;

/** Local midnight `days` days after `d`'s day. */
export const midnight = (d: Date, days = 1): Date => new Date(d.getFullYear(), d.getMonth(), d.getDate() + days);

/** Shown only while `state.key` equals `value`. */
export const stateIs = (key: string, value: unknown): WhenCondition => ({ path: `state.${key}`, eq: value }) as WhenCondition;

/** A tap that steps `state.key` through `first..last` and wraps: `$inc` below `last`, then
 *  back to `first` (two elements, one drawn). Runs in the widget, no app. */
export function cycle(key: string, first: number, last: number, el: WidgetElement): WidgetElement[] {
  return [
    { ...el, set: { [key]: "$inc" }, when: { path: `state.${key}`, lt: last } } as WidgetElement,
    { ...el, set: { [key]: first }, when: { not: { path: `state.${key}`, lt: last } } } as WidgetElement,
  ];
}

/** `el` with `on` merged while `state.key` is true, else `off`: a two-look toggle. */
export function flag(key: string, el: WidgetElement, on: Partial<WidgetElement>, off: Partial<WidgetElement>): WidgetElement[] {
  return [
    { ...el, ...on, when: { path: `state.${key}`, eq: true } } as WidgetElement,
    { ...el, ...off, when: { not: { path: `state.${key}`, eq: true } } } as WidgetElement,
  ];
}

type Family = "small" | "medium" | "large" | "extraLarge" | "extraLargePortrait" | "accessory";
/** An entry's `values` (contract v5): any JSON (a `bind` keeps arrays and numbers as they are). */
export type Args = Record<string, unknown>;

/** What a renderer below contract v5 (no `{{entry.…}}`) shows instead. */
const OLD_RENDERER: WidgetElement = { type: "text", content: "Update the app to show this widget", textStyle: "caption", alignment: "center" };

/** Demo values that move on by themselves: each family is a template reading `{{entry.…}}`
 *  (contract v5), written once; every time in `times` is a timeline entry carrying only its
 *  `values(at)`. WidgetKit, the Android alarm and the desktop renderer switch the entries
 *  with the app closed; the app's updater only moves the window on. `times[0]` is the base
 *  (now): the config's own `values`. */
export function ticking(
  prefix: string,
  families: Partial<Record<Family, WidgetElement>>,
  times: number[],
  args: (at: number) => Args,
): WidgetConfig {
  const names = Object.keys(families) as Family[];
  // `entry.at`: the entry's time; `entry.nx`: the next entry's (the `stamp` countdown).
  const clock = (t: number) => new Date(t).toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit", ...(APPLE ? {} : { second: "2-digit" }) });
  const values = (t: number, i: number): Args => ({ at: clock(t), nx: new Date(times[i + 1] ?? t + TICK_MS).toISOString(), ...args(t) });
  return {
    requires: { resolve: 5 },
    fallback: { small: OLD_RENDERER, medium: OLD_RENDERER, large: OLD_RENDERER },
    templates: Object.fromEntries(names.map((f) => [`${prefix}_${f}`, families[f]!])),
    ...(Object.fromEntries(names.map((f) => [f, { type: "use", template: `${prefix}_${f}` }])) as Partial<Record<Family, WidgetElement>>),
    values: values(times[0], 0),
    entries: times.slice(1).map((t, i) => ({ at: t, values: values(t, i + 1) })),
  };
}

/** Apple (macOS / iOS / iPadOS) draws with WidgetKit: it reloads at the last entry or the
 *  refresh interval (a daily budget of ~40–70, one reload per ~30 min), skips entries less
 *  than ~3 s apart, and archives every entry of a timeline (about 80 ms each, measured on
 *  macOS 26) before the widget shows any of it, one family after another, whenever the
 *  widgets become visible: 30 entries kept Notification Centre ~8 s on System. So its data
 *  steps every 3 minutes and a device timer shows the seconds between. Android (a
 *  main-thread timer while the app runs), the Windows Board and desktop windows step through
 *  every entry: one a second. */
export const APPLE = typeof navigator !== "undefined" && /Mac|iPhone|iPad|iPod/.test(navigator.userAgent);
export const TICK_MS = APPLE ? 3 * 60_000 : 1_000;

/** Apple's dense stretch: one reload's worth (30 min) at `TICK_MS`, 11 entries. */
const APPLE_DENSE_MS = 30 * 60_000;
/** Apple's tail step, out to `WINDOW_MS`: 6 more entries (~17 in all, ~1.4 s a family). */
const APPLE_TAIL_MS = 15 * 60_000;
/** Off Apple, after the seconds: one a step out to `WINDOW_MS` (40 entries). */
const TAIL_MS = 3 * 60_000;

/** Entry times of a live preset, now first, reaching `WINDOW_MS` ahead so it keeps moving
 *  with the app closed:
 *  - Apple: `TICK_MS` apart for 30 min, then every 15 min (the plugin hands WidgetKit up to
 *    30 per timeline: all of them, and after the 30 min reload the rest);
 *  - elsewhere: a second apart for `secondsMs` (the app's tick, inside it, keeps the seconds
 *    going while it runs), then every `tailMs` (3 min). */
export function liveTimes(nowMs: number, secondsMs = 90_000, tailMs = TAIL_MS): number[] {
  /** Grid times after `from` until the first at or past `end`. */
  const until = (from: number, stepMs: number, end: number) => {
    const out: number[] = [];
    for (let t = (Math.floor(from / stepMs) + 1) * stepMs; t - stepMs < end; t += stepMs) out.push(t);
    return out;
  };
  const dense = [nowMs, ...until(nowMs, TICK_MS, nowMs + (APPLE ? APPLE_DENSE_MS : secondsMs) - TICK_MS)];
  return [...dense, ...until(dense[dense.length - 1], APPLE ? APPLE_TAIL_MS : tailMs, nowMs + WINDOW_MS)];
}

/** How often a live preset's app tick moves its entries on (no reload: WidgetKit reads them at
 *  its next reload, the other hosts at once): well inside the 90 s of second entries. */
export const LIVE_INTERVAL_MS = APPLE ? 60_000 : 30_000;

/** A Refresh tap's seed: each `bump` moves the demo series on by `jumpMs`, so the values on
 *  screen change at once (the rebuild after the tap reloads the widget). */
export function seed(jumpMs: number) {
  let n = 0;
  return { shift: (at: number) => at + n * jumpMs, bump: () => ++n };
}

/** Point sizes of the text styles a `stamp` uses: a timer takes `fontSize` only. */
const STYLE_PT: Record<string, number> = { caption2: 11, caption: 12, footnote: 13, subheadline: 15 };

/** "<label>{{entry.at}}" and, on Apple, a timer counting the seconds down to the next entry. */
export function stamp(label: string, extra: Partial<WidgetElement>): WidgetElement {
  const { textStyle, ...rest } = extra as Partial<WidgetElement> & { textStyle?: string; fontSize?: number };
  const fontSize = rest.fontSize ?? STYLE_PT[textStyle ?? ""] ?? 12;
  return { type: "hstack", spacing: 4, children: [
    { type: "text", content: `${label}{{entry.at}}`, lineLimit: 1, ...extra } as WidgetElement,
    ...(APPLE ? [{ type: "timer", targetDate: "{{entry.nx}}", counting: "down", ...rest, fontSize } as WidgetElement] : []),
  ] };
}

/** `count` times: now, then every `stepMs` on the step grid. */
export function steps(nowMs: number, stepMs: number, count: number): number[] {
  const first = Math.floor(nowMs / stepMs) * stepMs;
  return [nowMs, ...Array.from({ length: count - 1 }, (_, i) => first + (i + 1) * stepMs)];
}

/** Times on the `stepMs` grid from now through the whole `WINDOW_MS`. */
export const ahead = (nowMs: number, stepMs: number): number[] => steps(nowMs, stepMs, Math.ceil(WINDOW_MS / stepMs) + 2);

/** A smooth deterministic demo series: the same `at` always gives the same value. */
export function wave(at: number, periodMs: number, min: number, max: number, phase = 0): number {
  const x = (at / periodMs) * 2 * Math.PI + phase;
  const v = 0.5 + 0.35 * Math.sin(x) + 0.15 * Math.sin(x * 3.7 + 1.3);
  return min + (max - min) * Math.min(1, Math.max(0, v));
}

/** Open-Meteo / WMO-style weather codes → SF Symbol, tint and words. */
export const WEATHER: Array<[string, ColorString, string]> = [
  ["sun.max.fill", "#ffcc00", "Sunny"],
  ["cloud.sun.fill", "#ffcc00", "Partly Cloudy"],
  ["cloud.fill", "#90a4ae", "Cloudy"],
  ["cloud.rain.fill", "#4fc3f7", "Rain"],
  ["cloud.bolt.rain.fill", "#a78bfa", "Storm"],
];
