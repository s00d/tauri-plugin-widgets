import type { ColorString, WidgetConfig, WidgetElement, ChartDataPoint } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";
import { APPLE, LIVE_INTERVAL_MS, flag, liveTimes, ticking, type Args } from "./live";

function tierColor(pct: number): ColorString {
  if (pct >= 85) return "#ef4444";
  if (pct >= 65) return "#f59e0b";
  return "#22c55e";
}

function tierLabel(pct: number): string {
  if (pct >= 85) return "CRITICAL";
  if (pct >= 65) return "WARNING";
  return "NORMAL";
}

function wave(t: number, freq: number, offset: number, min: number, max: number): number {
  const raw = Math.sin(t * freq + offset) * 0.5 + 0.5;
  const jitter = Math.sin(t * freq * 7.3 + offset * 3.1) * 0.08;
  return Math.min(max, Math.max(min, min + (max - min) * (raw + jitter)));
}

function buildChartData(t: number, freq: number, offset: number, min: number, max: number): ChartDataPoint[] {
  const labels = ["-6s", "-5s", "-4s", "-3s", "-2s", "-1s", "now"];
  return labels.map((label, i) => ({
    label,
    value: Math.round(wave(t - (6 - i), freq, offset, min, max)),
  }));
}

/** Alerts mute: a tap in the widget (`state.lm_mute`), no app. */
const mute = (fontSize: number): WidgetElement[] =>
  flag("lm_mute", { type: "button", label: "", set: { lm_mute: "$toggle" }, variant: "plain", fontSize, color: "secondaryLabel" } as WidgetElement,
    { label: "\u{1F515} Muted" }, { label: "\u{1F514} Alerts" });

const SERVERS = ["web-01", "web-02", "db-01", "cache"];

/** A server's look while `entry.up.<i>` is true, and while it is not. */
const byServer = (i: number, el: (up: boolean) => WidgetElement): WidgetElement[] => [
  { ...el(true), when: { path: `entry.up.${i}`, eq: true } } as WidgetElement,
  { ...el(false), when: { not: { path: `entry.up.${i}`, eq: true } } } as WidgetElement,
];

function serverDot(name: string, up: boolean): WidgetElement {
  return {
    type: "hstack", spacing: 3, children: [
      { type: "shape", shapeType: "circle", fill: up ? "#22c55e" : "#ef4444", size: 6 },
      { type: "text", content: name, textStyle: "caption2", color: up ? "secondaryLabel" : "#ef4444" },
    ],
  };
}

function serverCard(name: string, up: boolean): WidgetElement {
  return {
    type: "vstack", spacing: 3, alignment: "center", padding: 6,
    background: up
      ? { light: "#DCFCE7", dark: "#132f1e" }
      : { light: "#FEE2E2", dark: "#3b1111" },
    cornerRadius: 8,
    border: { color: up ? "#22c55e" : "#ef4444", width: 1 },
    children: [
      { type: "shape", shapeType: "circle", fill: up ? "#22c55e" : "#ef4444", size: 10 },
      { type: "text", content: name, textStyle: "caption2", fontWeight: "semibold", color: up ? "#86efac" : "#fca5a5" },
      { type: "text", content: up ? "ONLINE" : "DOWN", fontSize: 8, fontWeight: "bold", color: up ? "#22c55e" : "#ef4444" },
    ],
  };
}

/** A gauge of `key` (0–100 in `entry.<key>`, its share in `entry.<key>P`, its tier colour in `entry.<key>C`). */
const gauge = (key: string, label: string, extra: Partial<WidgetElement> = {}): WidgetElement =>
  ({ type: "gauge", value: 0, min: 0, max: 1, bind: { value: `entry.${key}P`, tint: `entry.${key}C` }, currentValueLabel: `{{entry.${key}}}%`, label, gaugeStyle: "circular", tint: "#22c55e", ...extra }) as WidgetElement;

/** The dashboard, written once: every reading comes from `{{entry.…}}` ([metricsAt]). */
function layouts(): Record<"small" | "medium" | "large", WidgetElement> {
  // The reading's time; on Apple a device timer counts the seconds to the next one too.
  const tick: WidgetElement = { type: "hstack", spacing: 4, children: [
    { type: "text", content: "{{entry.at}}", textStyle: "caption2", color: "secondaryLabel" },
    ...(APPLE ? [{ type: "timer", targetDate: "{{entry.nx}}", counting: "down", fontSize: 11, color: "secondaryLabel" } as WidgetElement] : []),
  ] };
  const status = (textStyle: string, size: number): WidgetElement[] => [
    { type: "shape", shapeType: "circle", fill: "#22c55e", size, bind: { fill: "entry.stC" } } as WidgetElement,
    { type: "text", content: "{{entry.st}}", textStyle, fontWeight: "bold", color: "#22c55e", bind: { color: "entry.stC" } } as WidgetElement,
  ];

  const small: WidgetElement = {
    type: "vstack", padding: 11, spacing: 5, cornerRadius: 16,
    background: { light: "#F0F4FF", dark: "#0f172a" },
    children: [
      { type: "hstack", spacing: 6, children: [...status("caption2", 8), { type: "spacer" }, ...mute(10)] },
      gauge("cpu", "CPU"),
      { type: "hstack", spacing: 8, children: [
        { type: "vstack", spacing: 1, alignment: "center", children: [
          { type: "text", content: "{{entry.ram}}%", fontSize: 13, fontWeight: "bold", color: "#22c55e", bind: { color: "entry.ramC" } } as WidgetElement,
          { type: "text", content: "RAM", textStyle: "caption2", color: "secondaryLabel" },
        ] },
        { type: "vstack", spacing: 1, alignment: "center", children: [
          { type: "text", content: "{{entry.net}}", fontSize: 13, fontWeight: "bold", color: "#38bdf8" },
          { type: "text", content: "MB/s", textStyle: "caption2", color: "secondaryLabel" },
        ] },
      ] },
      tick,
    ],
  };

  const medium: WidgetElement = {
    type: "hstack", padding: 14, spacing: 14, cornerRadius: 16,
    background: { light: "#F0F4FF", dark: "#0f172a" },
    children: [
      { type: "vstack", spacing: 6, alignment: "center", children: [
        { type: "hstack", spacing: 6, children: status("caption2", 8) },
        ...mute(10),
        gauge("cpu", "CPU"),
      ] },
      { type: "divider", color: "separator" },
      { type: "vstack", spacing: 5, alignment: "leading", flex: 1, children: [
        { type: "progress", value: 0, bind: { value: "entry.ramP", tint: "entry.ramC" }, tint: "#22c55e", label: "RAM: {{entry.ram}}%", color: "secondaryLabel" } as WidgetElement,
        { type: "progress", value: 0, bind: { value: "entry.diskP", tint: "entry.diskC" }, tint: "#22c55e", label: "Disk: {{entry.disk}}%", color: "secondaryLabel" } as WidgetElement,
        { type: "hstack", spacing: 4, children: [
          { type: "text", content: "Network: {{entry.net}} MB/s", textStyle: "caption2", color: "#38bdf8" },
        ] },
        { type: "hstack", spacing: 6, children: SERVERS.flatMap((name, i) => byServer(i, (up) => serverDot(name, up))) },
        tick,
      ] },
    ],
  };

  const large: WidgetElement = {
    type: "vstack", padding: 14, spacing: 5, cornerRadius: 16,
    background: { light: "#F0F4FF", dark: "#0f172a" },
    children: [
      { type: "hstack", spacing: 8, children: [
        { type: "shape", shapeType: "circle", fill: "#22c55e", size: 10, bind: { fill: "entry.stC" } } as WidgetElement,
        { type: "text", content: "Live Metrics", textStyle: "headline", color: "label" },
        { type: "spacer" },
        ...mute(11),
        { type: "text", content: "{{entry.st}}", textStyle: "caption", fontWeight: "bold", color: "#22c55e", bind: { color: "entry.stC" } } as WidgetElement,
      ] },
      { type: "divider", color: "separator" },
      { type: "hstack", spacing: 12, children: [
        gauge("cpu", "CPU", { flex: 1 }),
        gauge("ram", "RAM", { flex: 1 }),
        gauge("disk", "Disk", { flex: 1 }),
        { type: "vstack", spacing: 2, alignment: "center", flex: 1, children: [
          { type: "text", content: "{{entry.net}}", fontSize: 24, fontWeight: "bold", color: "#38bdf8" },
          { type: "text", content: "MB/s", textStyle: "caption2", color: "secondaryLabel" },
        ] },
      ] },
      { type: "divider", color: "separator" },
      { type: "text", content: "CPU History", textStyle: "footnote", fontWeight: "semibold", color: "secondaryLabel" },
      { type: "chart", chartType: "area", tint: "#22c55e", chartData: [], bind: { chartData: "entry.hist", tint: "entry.cpuC" } } as WidgetElement,
      { type: "text", content: "Servers", textStyle: "footnote", fontWeight: "semibold", color: "secondaryLabel" },
      { type: "grid", columns: 4, spacing: 8, rowSpacing: 8, children: SERVERS.flatMap((name, i) => byServer(i, (up) => serverCard(name, up))) },
      { type: "hstack", spacing: 8, children: [
        ...(["cpu", "ram", "disk"] as const).map((k): WidgetElement => (
          { type: "text", content: `${k === "cpu" ? "CPU" : k === "ram" ? "RAM" : "Disk"}: {{entry.${k}T}}`, textStyle: "caption2", fontWeight: "bold", color: "#22c55e", bind: { color: `entry.${k}C` } } as WidgetElement)),
        { type: "spacer" },
        tick,
      ] },
    ],
  };

  return { small, medium, large };
}

/** The readings at `ms` (a smooth demo signal): an entry's values. */
function metricsAt(ms: number): Args {
  const t = ms / 1000;
  const cpu = Math.round(wave(t, 0.3, 0, 15, 95));
  const ram = Math.round(wave(t, 0.15, 2, 40, 88));
  const disk = Math.round(wave(t, 0.05, 5, 55, 78));
  const net = Math.round(wave(t, 0.8, 1, 2, 48));
  const out: Args = {
    net,
    st: cpu >= 85 || ram >= 85 ? "CRITICAL" : cpu >= 65 || ram >= 65 ? "WARNING" : "HEALTHY",
    stC: cpu >= 85 || ram >= 85 ? "#ef4444" : cpu >= 65 || ram >= 65 ? "#f59e0b" : "#22c55e",
    up: [wave(t, 0.1, 0, 0, 1) > 0.15, wave(t, 0.08, 3, 0, 1) > 0.1, wave(t, 0.12, 6, 0, 1) > 0.2, wave(t, 0.07, 9, 0, 1) > 0.12],
    hist: buildChartData(t, 0.3, 0, 15, 95),
  };
  for (const [key, pct] of [["cpu", cpu], ["ram", ram], ["disk", disk]] as const) {
    out[key] = pct;
    out[`${key}P`] = pct / 100;
    out[`${key}C`] = tierColor(pct);
    out[`${key}T`] = tierLabel(pct);
  }
  return out;
}

/** Now, then a new reading per `liveTimes` entry (a second apart off Apple, 3 min on it),
 *  so the widget keeps moving with the app closed; the app's tick moves the window on. Each
 *  entry carries only its readings (contract v5); the dashboard is written once. */
function buildLiveMetrics(): WidgetConfig {
  // Off Apple 45 s of second entries (the app's 30 s tick stays inside them), then one
  // every 10 min out to the window.
  const times = liveTimes(Date.now(), 45_000, 10 * 60_000);
  return { state: { lm_mute: false }, ...ticking("lm", layouts(), times, metricsAt) };
}

export const liveMetrics: PresetDef = {
  icon: "\u{1F4C8}",
  name: "Live Metrics",
  config: buildLiveMetrics(),
  builder: buildLiveMetrics,
  intervalMs: LIVE_INTERVAL_MS,
};
