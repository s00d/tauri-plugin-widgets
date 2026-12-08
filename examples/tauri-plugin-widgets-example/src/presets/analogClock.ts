import type { ColorString, WidgetConfig, WidgetElement, CanvasDrawCommand } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";
import { ahead, ticking, type Args } from "./live";

/** One decimal is plenty for a face. */
const r1 = (v: number) => Math.round(v * 10) / 10;

/** Static dial (rim + hour marks): one `templates` entry per size, shared by every face. */
function dial(size: number): CanvasDrawCommand[] {
  const cx = size / 2;
  const cy = size / 2;
  const markers: CanvasDrawCommand[] = [];
  for (let i = 0; i < 12; i++) {
    const a = (i * 30 - 90) * Math.PI / 180;
    const inner = i % 3 === 0 ? size * 0.37 : size * 0.41;
    const outer = size * 0.43;
    markers.push({
      draw: "line",
      x1: cx + inner * Math.cos(a), y1: cy + inner * Math.sin(a),
      x2: cx + outer * Math.cos(a), y2: cy + outer * Math.sin(a),
      stroke: "#e2e8f0", strokeWidth: i % 3 === 0 ? Math.max(1.4, size * 0.015) : Math.max(1, size * 0.01), lineCap: "round",
    });
  }
  const cmds: CanvasDrawCommand[] = [
    { draw: "circle", cx, cy, r: size * 0.47, fill: "#1e293b", stroke: "#475569", strokeWidth: Math.max(1.5, size * 0.015) },
    ...markers,
  ];
  return cmds.map((c) => Object.fromEntries(Object.entries(c).map(([k, v]) => [k, typeof v === "number" ? r1(v) : v])) as CanvasDrawCommand);
}

/** Hands (and the hub) of a face of `size`, written once: the hand tips come from the entry's
 *  `values` (contract v5) through `bind` on each line ([handTips]). */
function hands(size: number, key: string): CanvasDrawCommand[] {
  const c = r1(size / 2);
  return [
    { draw: "line", x1: c, y1: c, x2: c, y2: c, stroke: "#f1f5f9", strokeWidth: r1(Math.max(2.4, size * 0.03)), lineCap: "round",
      bind: { x2: `entry.${key}.hx`, y2: `entry.${key}.hy` } },
    { draw: "line", x1: c, y1: c, x2: c, y2: c, stroke: "#cbd5e1", strokeWidth: r1(Math.max(1.6, size * 0.02)), lineCap: "round",
      bind: { x2: `entry.${key}.mx`, y2: `entry.${key}.my` } },
    { draw: "circle", cx: c, cy: c, r: r1(Math.max(2.5, size * 0.026)), fill: "#ef4444" },
  ];
}

/** Hour and minute hand tips of a face of `size` at these angles: what an entry carries per face. */
function handTips(size: number, hAngle: number, mAngle: number): Args {
  const c = size / 2;
  const at = (len: number, a: number) => [r1(c + size * len * Math.cos(a)), r1(c + size * len * Math.sin(a))];
  const [hx, hy] = at(0.23, hAngle);
  const [mx, my] = at(0.31, mAngle);
  return { hx, hy, mx, my };
}

const SIZES = [72, 88, 128, 148];

/** Dial template + a hands canvas on top (same size, both shrink alike). */
function clockCanvas(size: number, key: string): WidgetElement {
  return {
    type: "zstack",
    // Let the canvas shrink inside WidgetKit families without clipping.
    flex: 1,
    children: [
      { type: "use", template: `dial${size}` },
      { type: "canvas", width: size, height: size, flex: 1, elements: hands(size, key) },
    ],
  };
}

/** Digital time that runs on the device: a timer counting up from the entry's local midnight. */
function liveTime(fontSize: number, fontWeight: "semibold" | "bold", color: ColorString): WidgetElement {
  return {
    type: "timer", counting: "up", showHours: true,
    startDate: "{{entry.mid}}", targetDate: "{{entry.end}}",
    fontSize, fontWeight, color,
  };
}

const CITIES: Array<[string, string]> = [["Tokyo", "Asia/Tokyo"], ["London", "Europe/London"], ["New York", "America/New_York"]];

/** Hour and minute of `now` in `zone` (daylight saving included). */
function zoneTime(now: Date, zone: string): [number, number] {
  const parts = new Intl.DateTimeFormat("en-US", { timeZone: zone, hour: "numeric", minute: "numeric", hourCycle: "h23" }).formatToParts(now);
  const get = (t: string) => Number(parts.find((x) => x.type === t)?.value ?? 0);
  return [get("hour"), get("minute")];
}

/** The faces, written once: hands, times and dates come from `{{entry.…}}` ([clockValues]).
 *  No second hand: WidgetKit cannot redraw it every second, so it would stand still; the
 *  digital time (a device-driven timer) shows the seconds instead. */
function clockLayouts(): Record<"small" | "medium" | "large" | "extraLargePortrait", WidgetElement> {
  // Logical design sizes — renderer fits them into the family with uniform scale.
  // Keep under typical content areas: small≈130, medium height≈140, large half≈150.
  const smallSize = 72;
  const mediumSize = 128;
  const largeSize = 128;

  // Fits the Widgets Board's Small card too (300 x 146, ~105 px for content): the Board
  // draws a card whose content is taller than that blank.
  const small: WidgetElement = {
    type: "hstack", spacing: 8, padding: 12, cornerRadius: 16, alignment: "center",
    background: { gradientType: "linear", colors: ["#0f172a", "#1e293b"], direction: "topToBottom" },
    children: [
      // Its own size (no flex, a frame): a flexible face grows to the Board column width.
      { ...clockCanvas(smallSize, "l72"), flex: undefined, frame: { width: smallSize, height: smallSize } } as WidgetElement,
      liveTime(13, "semibold", "#94a3b8"),
    ],
  };

  const medium: WidgetElement = {
    type: "hstack", spacing: 12, padding: 14, cornerRadius: 16, alignment: "center",
    background: { gradientType: "linear", colors: ["#0f172a", "#1e293b"], direction: "leadingToTrailing" },
    children: [
      clockCanvas(mediumSize, "l128"),
      { type: "vstack", spacing: 6, alignment: "leading", flex: 1, children: [
        liveTime(22, "bold", "#f1f5f9"),
        { type: "text", content: "{{entry.date}}", fontSize: 12, color: "#94a3b8", lineLimit: 1 },
        { type: "spacer" },
        { type: "label", text: "{{entry.tz}}", systemName: "globe", fontSize: 11, color: "#64748b" },
      ] },
    ],
  };

  const largeChildren: WidgetElement[] = [
    { type: "text", content: "World Clock", fontSize: 15, fontWeight: "bold", color: "#f1f5f9", alignment: "center" },
    { type: "hstack", spacing: 10, alignment: "center", children: [
      { type: "vstack", spacing: 4, alignment: "center", flex: 1, children: [
        clockCanvas(largeSize, "l128"),
        { type: "text", content: "Local", fontSize: 11, color: "#94a3b8", alignment: "center" },
      ] },
      // The second city: tap it to step Tokyo → London → New York, in the widget (`state.city`).
      ...CITIES.map(([name], i): WidgetElement => ({
        type: "link", flex: 1, set: { city: (i + 1) % CITIES.length }, when: { path: "state.city", eq: i }, children: [
          { type: "vstack", spacing: 4, alignment: "center", children: [
            clockCanvas(largeSize, `c128_${i}`),
            { type: "text", content: `${name} ↻`, fontSize: 11, color: "#94a3b8", alignment: "center" },
          ] },
        ],
      })),
    ] },
    // Below the faces: the live local time and every city's time (moved by the minute entries).
    { ...liveTime(28, "bold", "#f1f5f9"), alignment: "center" } as WidgetElement,
    { type: "divider", color: "#334155" },
    ...CITIES.map(([name], i): WidgetElement => ({ type: "hstack", spacing: 8, children: [
      { type: "label", text: name, systemName: "globe", fontSize: 13, color: "#cbd5e1" },
      { type: "spacer" },
      { type: "text", content: `{{entry.ct${i}}}`, fontSize: 13, fontWeight: "semibold", color: "#f1f5f9" },
    ] })),
  ];
  const footer: WidgetElement[] = [
    { type: "spacer" },
    { type: "text", content: "{{entry.day}}", fontSize: 12, color: "#64748b", alignment: "center" },
  ];
  const frame = (children: WidgetElement[]): WidgetElement => ({
    type: "vstack", spacing: 6, padding: 14, cornerRadius: 16, alignment: "center",
    background: { gradientType: "linear", colors: ["#0f172a", "#1e293b", "#0f172a"], direction: "topToBottom" },
    children,
  });

  const large = frame([...largeChildren, ...footer]);

  // iPhone extra-large (iOS 27, 4×6): the large face, then every city's dial in the extra third.
  const extraLargePortrait = frame([
    ...largeChildren,
    { type: "divider", color: "#334155" },
    { type: "hstack", spacing: 8, alignment: "center", children: CITIES.map(([name], i): WidgetElement => ({
      type: "vstack", spacing: 4, alignment: "center", flex: 1, children: [
        clockCanvas(88, `c88_${i}`),
        { type: "text", content: name, fontSize: 11, color: "#94a3b8", alignment: "center" },
      ],
    })) },
    ...footer,
  ]);

  return { small, medium, large, extraLargePortrait };
}

/** What the faces show at `t`: hand tips per face, the city times, the dates. */
function clockValues(t: number): Args {
  const now = new Date(t);
  const deg = (v: number) => (v - 90) * Math.PI / 180;
  const [lh, lm] = [deg(((now.getHours() % 12) + now.getMinutes() / 60) * 30), deg(now.getMinutes() * 6)];
  const tzOffset = now.getTimezoneOffset();
  const mid = new Date(now);
  mid.setHours(0, 0, 0, 0);
  const out: Args = {
    l72: handTips(72, lh, lm),
    l128: handTips(128, lh, lm),
    date: now.toLocaleDateString("en-US", { weekday: "long", month: "short", day: "numeric" }),
    day: now.toLocaleDateString("en-US", { weekday: "short", month: "short", day: "numeric" }),
    tz: "UTC" + (tzOffset <= 0 ? "+" : "-") + Math.abs(tzOffset / 60),
    mid: mid.toISOString(),
    end: new Date(mid.getTime() + 24 * 3600 * 1000).toISOString(),
  };
  CITIES.forEach(([, zone], i) => {
    const [ch, cm] = zoneTime(now, zone);
    const [h, m] = [deg(((ch % 12) + cm / 60) * 30), deg(cm * 6)];
    out[`c128_${i}`] = handTips(128, h, m);
    out[`c88_${i}`] = handTips(88, h, m);
    out[`ct${i}`] = `${String(ch).padStart(2, "0")}:${String(cm).padStart(2, "0")}`;
  });
  return out;
}

/** Now plus timeline entries through the window, so the hands move with the app closed:
 *  one a minute for the next 15 minutes, then one every 5 minutes. Each entry carries only
 *  its values (contract v5); the faces are written once. */
let cached: { minute: number; config: WidgetConfig } | null = null;

/** The 1 s tick only rebuilds when the minute changes. */
function buildClockConfig(): WidgetConfig {
  const minute = Math.floor(Date.now() / 60_000);
  if (cached?.minute !== minute) cached = { minute, config: buildClockConfigNow() };
  return cached.config;
}

function buildClockConfigNow(): WidgetConfig {
  const now = Date.now();
  const soon = ahead(now, 60_000).slice(1, 16);
  const later = ahead(now, 5 * 60_000).filter((t) => t > soon[soon.length - 1]);
  const config = ticking("clock", clockLayouts(), [now, ...soon, ...later], clockValues);
  const dials = Object.fromEntries(
    SIZES.map((sz) => [`dial${sz}`, { type: "canvas", width: sz, height: sz, flex: 1, elements: dial(sz) } as WidgetElement]),
  );
  return { state: { city: 0 }, ...config, templates: { ...config.templates, ...dials } };
}

export const analogClock: PresetDef = {
  icon: "\u{1F570}",
  name: "Analog Clock",
  config: buildClockConfig(),
  builder: buildClockConfig,
  // The config changes once a minute (no second hand): a 1 s tick catches it within a second
  // (the builder reuses the minute's config; the updater skips unchanged configs).
  intervalMs: 1000,
};
