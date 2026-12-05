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

type Family = "small" | "medium" | "large" | "extraLarge";
/** `use` args: any JSON (a `bind` keeps arrays and numbers as they are). */
export type Args = Record<string, unknown>;

/** Demo values that move on by themselves: each family is a template reading `{{arg.…}}`,
 *  and every time in `times` is a timeline entry that `use`s it with `args(at)`. WidgetKit,
 *  the Android alarm and the desktop renderer switch the entries with the app closed; the
 *  app's updater only moves the window on. `times[0]` is the base (now). */
export function ticking(
  prefix: string,
  families: Partial<Record<Family, WidgetElement>>,
  times: number[],
  args: (at: number) => Args,
): WidgetConfig {
  const names = Object.keys(families) as Family[];
  const at = (t: number) =>
    Object.fromEntries(names.map((f) => [f, { type: "use", template: `${prefix}_${f}`, args: args(t) }])) as Partial<Record<Family, WidgetElement>>;
  return {
    templates: Object.fromEntries(names.map((f) => [`${prefix}_${f}`, families[f]!])),
    ...at(times[0]),
    entries: times.slice(1).map((t) => ({ at: t, ...at(t) })),
  };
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
