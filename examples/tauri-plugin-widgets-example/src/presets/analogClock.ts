import type { ColorString, WidgetConfig, WidgetElement, CanvasDrawCommand } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";
import { ahead } from "./live";

/** Static dial (rim + hour marks): one `templates` entry per size, shared by every face. */
function dial(size: number): CanvasDrawCommand[] {
  return clockCommands(size, NaN, NaN, NaN, true);
}

/** Hands (and the hub) only. */
function hands(size: number, hAngle: number, mAngle: number, sAngle: number): CanvasDrawCommand[] {
  return clockCommands(size, hAngle, mAngle, sAngle, false);
}

function clockCommands(size: number, hAngle: number, mAngle: number, sAngle: number, dialOnly: boolean): CanvasDrawCommand[] {
  const cx = size / 2;
  const cy = size / 2;
  const outerR = size * 0.47;
  const majorInnerR = size * 0.37;
  const minorInnerR = size * 0.41;
  const markerOuterR = size * 0.43;
  const hourLen = size * 0.23;
  const minLen = size * 0.31;
  const secLen = size * 0.35;

  const markers: CanvasDrawCommand[] = [];
  for (let i = 0; i < 12; i++) {
    const a = (i * 30 - 90) * Math.PI / 180;
    const r1 = i % 3 === 0 ? majorInnerR : minorInnerR;
    const r2 = markerOuterR;
    markers.push({
      draw: "line",
      x1: cx + r1 * Math.cos(a), y1: cy + r1 * Math.sin(a),
      x2: cx + r2 * Math.cos(a), y2: cy + r2 * Math.sin(a),
      stroke: "#e2e8f0", strokeWidth: i % 3 === 0 ? Math.max(1.4, size * 0.015) : Math.max(1, size * 0.01), lineCap: "round",
    });
  }

  if (dialOnly) {
    return roundCommands([
      { draw: "circle", cx, cy, r: outerR, fill: "#1e293b", stroke: "#475569", strokeWidth: Math.max(1.5, size * 0.015) },
      ...markers,
    ]);
  }
  return roundCommands([
    { draw: "line", x1: cx, y1: cy, x2: cx + hourLen * Math.cos(hAngle), y2: cy + hourLen * Math.sin(hAngle), stroke: "#f1f5f9", strokeWidth: Math.max(2.4, size * 0.03), lineCap: "round" },
    { draw: "line", x1: cx, y1: cy, x2: cx + minLen * Math.cos(mAngle), y2: cy + minLen * Math.sin(mAngle), stroke: "#cbd5e1", strokeWidth: Math.max(1.6, size * 0.02), lineCap: "round" },
    ...(Number.isNaN(sAngle)
      ? []
      : [{ draw: "line", x1: cx, y1: cy, x2: cx + secLen * Math.cos(sAngle), y2: cy + secLen * Math.sin(sAngle), stroke: "#ef4444", strokeWidth: Math.max(1, size * 0.01), lineCap: "round" } as CanvasDrawCommand]),
    { draw: "circle", cx, cy, r: Math.max(2.5, size * 0.026), fill: "#ef4444" },
  ]);
}

/** One decimal is plenty for a face (keeps 15 timeline entries small). */
function roundCommands(cmds: CanvasDrawCommand[]): CanvasDrawCommand[] {
  return cmds.map(
    (c) =>
      Object.fromEntries(
        Object.entries(c).map(([k, v]) => [k, typeof v === "number" ? Math.round(v * 10) / 10 : v]),
      ) as CanvasDrawCommand,
  );
}

const SIZES = [72, 88, 128, 148];

/** Dial template + a hands canvas on top (same size, both shrink alike). */
function clockCanvas(size: number, hAngle: number, mAngle: number, sAngle: number): WidgetElement {
  return {
    type: "zstack",
    // Let the canvas shrink inside WidgetKit families without clipping.
    flex: 1,
    children: [
      { type: "use", template: `dial${size}` },
      { type: "canvas", width: size, height: size, flex: 1, elements: hands(size, hAngle, mAngle, sAngle) },
    ],
  };
}

/** Digital time that runs on the device: a timer counting up from local midnight. */
function liveTime(now: Date, fontSize: number, fontWeight: "semibold" | "bold", color: ColorString): WidgetElement {
  const midnight = new Date(now);
  midnight.setHours(0, 0, 0, 0);
  const end = new Date(midnight.getTime() + 24 * 3600 * 1000);
  return {
    type: "timer", counting: "up", showHours: true,
    startDate: midnight.toISOString(), targetDate: end.toISOString(),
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

/** Faces for `now`. `seconds: false` (WidgetKit timeline entries) drops the second hand,
 *  which WidgetKit cannot redraw every second. */
function clockLayouts(now: Date, seconds: boolean): Pick<WidgetConfig, "small" | "medium" | "large" | "extraLargePortrait"> {
  const h = now.getHours() % 12;
  const m = now.getMinutes();
  // Sweeping second hand: milliseconds too (the preset ticks every 100 ms).
  const sf = now.getSeconds() + now.getMilliseconds() / 1000;
  const hAngle = ((h + m / 60) * 30 - 90) * Math.PI / 180;
  const mAngle = ((m + (seconds ? sf : 0) / 60) * 6 - 90) * Math.PI / 180;
  const sAngle = seconds ? (sf * 6 - 90) * Math.PI / 180 : NaN;
  // Logical design sizes — renderer fits them into the family with uniform scale.
  // Keep under typical content areas: small≈130, medium height≈140, large half≈150.
  const smallSize = 72;
  const mediumSize = 128;
  const largeSize = 128;
  const dateStr = now.toLocaleDateString("en-US", { weekday: "long", month: "short", day: "numeric" });
  const tzOffset = now.getTimezoneOffset();
  const tz = "UTC" + (tzOffset <= 0 ? "+" : "-") + Math.abs(tzOffset / 60);

  // Fits the Widgets Board's Small card too (300 x 146, ~105 px for content): the Board
  // draws a card whose content is taller than that blank.
  const small: WidgetElement = {
    type: "hstack", spacing: 8, padding: 12, cornerRadius: 16, alignment: "center",
    background: { gradientType: "linear", colors: ["#0f172a", "#1e293b"], direction: "topToBottom" },
    children: [
      // Its own size (no flex, a frame): a flexible face grows to the Board column width.
      { ...clockCanvas(smallSize, hAngle, mAngle, sAngle), flex: undefined, frame: { width: smallSize, height: smallSize } } as WidgetElement,
      liveTime(now, 13, "semibold", "#94a3b8"),
    ],
  };

  const medium: WidgetElement = {
    type: "hstack", spacing: 12, padding: 14, cornerRadius: 16, alignment: "center",
    background: { gradientType: "linear", colors: ["#0f172a", "#1e293b"], direction: "leadingToTrailing" },
    children: [
      clockCanvas(mediumSize, hAngle, mAngle, sAngle),
      { type: "vstack", spacing: 6, alignment: "leading", flex: 1, children: [
        liveTime(now, 22, "bold", "#f1f5f9"),
        { type: "text", content: dateStr, fontSize: 12, color: "#94a3b8", lineLimit: 1 },
        { type: "spacer" },
        { type: "label", text: tz, systemName: "globe", fontSize: 11, color: "#64748b" },
      ] },
    ],
  };

  const a = (v: number) => (v - 90) * Math.PI / 180;
  const cityHands = (zone: string): [number, number] => {
    const [ch, cm] = zoneTime(now, zone);
    return [a(((ch % 12) + cm / 60) * 30), a((cm + (seconds ? sf : 0) / 60) * 6)];
  };
  const largeChildren: WidgetElement[] = [
    { type: "text", content: "World Clock", fontSize: 15, fontWeight: "bold", color: "#f1f5f9", alignment: "center" },
    { type: "hstack", spacing: 10, alignment: "center", children: [
      { type: "vstack", spacing: 4, alignment: "center", flex: 1, children: [
        clockCanvas(largeSize, hAngle, mAngle, sAngle),
        { type: "text", content: "Local", fontSize: 11, color: "#94a3b8", alignment: "center" },
      ] },
      // The second city: tap it to step Tokyo → London → New York, in the widget (`state.city`).
      ...CITIES.map(([name, zone], i): WidgetElement => {
        const [hA, mA] = cityHands(zone);
        return {
          type: "link", flex: 1, set: { city: (i + 1) % CITIES.length }, when: { path: "state.city", eq: i }, children: [
            { type: "vstack", spacing: 4, alignment: "center", children: [
              clockCanvas(largeSize, hA, mA, sAngle),
              { type: "text", content: `${name} ↻`, fontSize: 11, color: "#94a3b8", alignment: "center" },
            ] },
          ],
        };
      }),
    ] },
    // Below the faces: the live local time and every city's time (moved by the minute entries).
    { ...liveTime(now, 28, "bold", "#f1f5f9"), alignment: "center" } as WidgetElement,
    { type: "divider", color: "#334155" },
    ...CITIES.map(([name, zone]): WidgetElement => {
      const [ch, cm] = zoneTime(now, zone);
      return { type: "hstack", spacing: 8, children: [
        { type: "label", text: name, systemName: "globe", fontSize: 13, color: "#cbd5e1" },
        { type: "spacer" },
        { type: "text", content: `${String(ch).padStart(2, "0")}:${String(cm).padStart(2, "0")}`, fontSize: 13, fontWeight: "semibold", color: "#f1f5f9" },
      ] };
    }),
  ];
  const footer: WidgetElement[] = [
    { type: "spacer" },
    { type: "text", content: now.toLocaleDateString("en-US", { weekday: "short", month: "short", day: "numeric" }), fontSize: 12, color: "#64748b", alignment: "center" },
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
    { type: "hstack", spacing: 8, alignment: "center", children: CITIES.map(([name, zone]): WidgetElement => {
      const [hA, mA] = cityHands(zone);
      return { type: "vstack", spacing: 4, alignment: "center", flex: 1, children: [
        clockCanvas(88, hA, mA, sAngle),
        { type: "text", content: name, fontSize: 11, color: "#94a3b8", alignment: "center" },
      ] };
    }) },
    ...footer,
  ]);

  return { small, medium, large, extraLargePortrait };
}

/** Now plus timeline entries through the window, so the hands move with the app closed:
 *  one a minute for the next 15 minutes, then one every 5 minutes (a face is ~5 kB). */
let cached: { minute: number; config: WidgetConfig } | null = null;

/** The 1 s tick only rebuilds when the minute changes: a build is ~150 ms on a slow phone. */
function buildClockConfig(): WidgetConfig {
  const minute = Math.floor(Date.now() / 60_000);
  if (cached?.minute !== minute) cached = { minute, config: buildClockConfigNow() };
  return cached.config;
}

function buildClockConfigNow(): WidgetConfig {
  const now = new Date();
  const soon = ahead(now.getTime(), 60_000).slice(1, 16);
  const later = ahead(now.getTime(), 5 * 60_000).filter((t) => t > soon[soon.length - 1]);
  const entries = [...soon, ...later].map((t) => ({ at: t, ...clockLayouts(new Date(t), false) }));
  const templates = Object.fromEntries(
    SIZES.map((sz) => [`dial${sz}`, { type: "canvas", width: sz, height: sz, flex: 1, elements: dial(sz) } as WidgetElement]),
  );
  // No second hand anywhere: WidgetKit cannot redraw it every second, so it would stand
  // still; the digital time (a device-driven timer) shows the seconds instead.
  return { state: { city: 0 }, ...clockLayouts(now, false), entries, templates };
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
