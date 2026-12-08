import type { ColorString, WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";
import { type Args, LIVE_INTERVAL_MS, WEATHER, flag, liveTimes, seed, stamp, ticking, wave } from "./live";

/** Demo weather that changes by itself: a timeline entry per `TICK_MS` (`liveTimes`), each
 *  with its own sky, temperature and forecast (a fast demo series, no network: a test bench,
 *  the "day" passes in 10 minutes). Refresh moves the series on at once. */

const BG = { light: "#E8F4FD", dark: "#1a1a2e" } as const;
const TEMP = { light: "#1a1a2e", dark: "#ffffff" } as const;
/** The demo day: the current conditions cycle this fast. */
const DAY_MS = 10 * 60_000;
const refreshSeed = seed(2 * 60_000);

/** Sky `0..4` (an index into `WEATHER`) as one element per kind; `path` picks the drawn one. */
const sky = (path: string, make: (icon: string, tint: ColorString, words: string) => WidgetElement): WidgetElement[] =>
  WEATHER.map(([icon, tint, words], k) => ({ ...make(icon, tint, words), when: { path, eq: k } }) as WidgetElement);
const icon = (key: string, size: number) =>
  sky(`entry.${key}`, (systemName, color) => ({ type: "image", systemName, color, size }));
const words = (key: string, textStyle: "footnote" | "subheadline" | "headline") =>
  sky(`entry.${key}`, (_i, _c, content) => ({ type: "text", content, textStyle, color: "secondaryLabel" }));
const temp = (fontSize: number): WidgetElement =>
  ({ type: "text", content: "{{entry.t}}°", fontSize, fontWeight: "bold", color: TEMP, transition: "numeric" });

/** Tap the line under the sky: today's high / low or the wind (state `wx_d`, in the widget). */
const detail = (fontSize: number, alignment?: "leading"): WidgetElement[] =>
  flag("wx_d", { type: "button", label: "", set: { wx_d: "$toggle" }, fontSize, color: "secondaryLabel", variant: "plain", ...(alignment ? { alignment, padding: 0 } : {}) } as WidgetElement,
    { label: "Wind {{entry.w}} mph · {{entry.hum}}%" },
    { label: "H {{entry.hi0}}° · L {{entry.lo0}}°" });

const refresh: WidgetElement = {
  type: "button", label: "Refresh", action: "refresh_weather",
  backgroundColor: { light: "#2196F3", dark: "#334155" }, color: "#ffffff", fontSize: 12, cornerRadius: 6,
};

function day(i: number, size: number, both: boolean): WidgetElement {
  return {
    type: "vstack", alignment: "center", spacing: 2, flex: 1, children: [
      { type: "text", content: `{{entry.n${i}}}`, textStyle: "caption2", color: "secondaryLabel" },
      ...icon(`k${i}`, size),
      { type: "text", content: both ? `{{entry.hi${i}}}°/{{entry.lo${i}}}°` : `{{entry.hi${i}}}°`,
        textStyle: both ? "caption" : "footnote", color: "label", lineLimit: 1 },
    ],
  };
}

const small: WidgetElement = {
  type: "vstack", padding: 14, spacing: 6, cornerRadius: 16, background: BG,
  children: [
    { type: "hstack", spacing: 8, children: [...icon("k", 28), temp(30)] },
    ...words("k", "footnote"),
    ...detail(11, "leading"),
    stamp("San Francisco · ", { textStyle: "caption", color: "secondaryLabel" }),
  ],
};

const medium: WidgetElement = {
  type: "hstack", padding: 14, spacing: 14, cornerRadius: 16, background: BG,
  children: [
    { type: "vstack", spacing: 4, alignment: "center", flex: 1, children: [
      // The sky's words make room for the time (the icon shows the sky): a fifth line did
      // not fit the medium height (170 > 155 pt on iOS).
      ...icon("k", 40), temp(36), ...detail(10),
      stamp("", { textStyle: "caption2", color: "secondaryLabel" }),
    ]},
    { type: "divider", color: "separator" },
    { type: "hstack", spacing: 10, alignment: "bottom", flex: 1, children: [1, 2, 3].map((i) => day(i, 16, false)) },
  ],
};

const large: WidgetElement = {
  type: "vstack", padding: 16, spacing: 8, cornerRadius: 16, background: BG,
  children: [
    { type: "hstack", spacing: 12, children: [
      ...icon("k", 48),
      { type: "vstack", spacing: 2, alignment: "leading", flex: 1, children: [
        temp(42),
        ...words("k", "subheadline"),
        stamp("San Francisco, CA · ", { textStyle: "caption", color: "secondaryLabel" }),
      ]},
    ]},
    { type: "divider", color: "separator" },
    { type: "hstack", spacing: 8, children: [0, 1, 2, 3, 4].map((i) => day(i, 18, true)) },
    { type: "divider", color: "separator" },
    { type: "hstack", spacing: 12, children: [
      { type: "vstack", spacing: 2, children: [
        { type: "text", content: "Humidity", textStyle: "caption", color: "secondaryLabel" },
        { type: "text", content: "{{entry.hum}}%", fontSize: 16, fontWeight: "semibold", color: "#4fc3f7", transition: "numeric" },
      ]},
      { type: "vstack", spacing: 2, children: [
        { type: "text", content: "Wind", textStyle: "caption", color: "secondaryLabel" },
        { type: "text", content: "{{entry.w}} mph", fontSize: 16, fontWeight: "semibold", color: "#a5b4fc", transition: "numeric" },
      ]},
      { type: "vstack", spacing: 2, children: [
        { type: "text", content: "UV Index", textStyle: "caption", color: "secondaryLabel" },
        { type: "text", content: "{{entry.uv}}", fontSize: 16, fontWeight: "semibold", color: "#fbbf24" },
      ]},
      { type: "spacer" },
      refresh,
    ]},
  ],
};

// iPad / Mac / iPhone (iOS 26+) `.systemExtraLarge`: now on the left, the week on the right.
const extraLarge: WidgetElement = {
  type: "hstack", padding: 18, spacing: 18, cornerRadius: 16, background: BG,
  children: [
    { type: "vstack", spacing: 6, alignment: "leading", flex: 1, children: [
      ...icon("k", 56), temp(56), ...words("k", "headline"),
      stamp("San Francisco, CA · ", { textStyle: "subheadline", color: "secondaryLabel" }),
      ...detail(12, "leading"),
      { type: "spacer" },
      { type: "hstack", spacing: 16, children: [
        { type: "text", content: "Humidity {{entry.hum}}%", textStyle: "caption", color: "#4fc3f7" },
        { type: "text", content: "Wind {{entry.w}} mph", textStyle: "caption", color: "#a5b4fc" },
        { type: "text", content: "UV {{entry.uv}}", textStyle: "caption", color: "#fbbf24" },
      ]},
    ]},
    { type: "divider", color: "separator" },
    { type: "vstack", spacing: 8, flex: 1, children: [
      ...[0, 1, 2, 3, 4, 5].map((i): WidgetElement => ({
        type: "hstack", spacing: 10, children: [
          { type: "text", content: `{{entry.n${i}}}`, textStyle: "footnote", color: "secondaryLabel" },
          ...icon(`k${i}`, 18),
          { type: "spacer" },
          { type: "text", content: `{{entry.hi${i}}}°/{{entry.lo${i}}}°`, textStyle: "footnote", color: "label", lineLimit: 1 },
        ],
      })),
      refresh,
    ]},
  ],
};

/** The demo weather at `at`: the sky follows the temperature curve, days follow the date. */
function weatherAt(real: number): Args {
  const at = refreshSeed.shift(real);
  const t = wave(at, DAY_MS, 56, 76);
  const kind = (v: number) => (v > 71 ? 0 : v > 67 ? 1 : v > 63 ? 2 : v > 59 ? 3 : 4);
  const d = new Date(real);
  const args: Args = {
    t: t.toFixed(1), k: kind(t), hum: wave(at, DAY_MS / 3, 45, 85, 2).toFixed(1), // Gusts build 0.1 mph a second from 4 to 17.9 and drop back: a step every second.
    w: (4 + (Math.floor(at / 1000) % 140) / 10).toFixed(1),
    uv: Math.round(wave(at, DAY_MS, 1, 8, -0.6)),
  };
  for (let i = 0; i < 6; i++) {
    const noon = new Date(d.getFullYear(), d.getMonth(), d.getDate() + i, 12).getTime();
    const hi = wave(noon, 5 * 86_400_000, 64, 78, 0.4);
    args[`n${i}`] = i === 0 ? "Today" : new Date(noon).toLocaleDateString("en-US", { weekday: "short" });
    args[`k${i}`] = kind(hi - 2);
    args[`hi${i}`] = Math.round(hi);
    args[`lo${i}`] = Math.round(hi - 14);
  }
  return args;
}


/** Now plus the `liveTimes` entries. */
function buildWeather(): WidgetConfig {
  return { state: { wx_d: false }, ...ticking("wx", { small, medium, large, extraLarge }, liveTimes(Date.now()), weatherAt) };
}

export const weather: PresetDef = {
  icon: "\u{1F324}",
  name: "Weather",
  onAction(action, _payload, log) {
    if (action === "refresh_weather") log(`Weather refreshed: demo series moved on 2 min (seed ${refreshSeed.bump()})`);
  },
  config: buildWeather(),
  builder: buildWeather,
  intervalMs: LIVE_INTERVAL_MS,
};
