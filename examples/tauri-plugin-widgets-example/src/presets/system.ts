import type { ColorString, WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";
import { type Args, LIVE_INTERVAL_MS, flag, liveTimes, seed, stamp, ticking, wave } from "./live";

/** Demo system monitor that moves by itself: gauges and the CPU chart change every `TICK_MS`
 *  (`liveTimes` entries), the uptime runs on the device clock (a timer), a tap flips the
 *  gauges between CPU / RAM and Disk / Temp inside the widget (`sys_p`), and Refresh moves
 *  the demo series on at once. */

/** CPU chart point spacing: 7 points span the last 3 minutes. */
const STEP = 30_000;
const refreshSeed = seed(90_000);
const BG = { light: "#F0F4FF", dark: "#1a1b26" } as const;
const GREY = { light: "#6B7280", dark: "#7a83a0" } as const;
/** Demo boot: 4 d 12 h before the app started; the uptime counts up from there. */
const BOOTED = Date.now() - (4 * 24 + 12) * 3_600_000;

const gauge = (key: string, label: string, tint: ColorString, extra: Partial<WidgetElement> = {}): WidgetElement =>
  ({ type: "gauge", value: 0, min: 0, max: 1, bind: { value: `entry.${key}` }, currentValueLabel: `{{entry.${key}L}}`, label, gaugeStyle: "circular", tint, ...extra }) as WidgetElement;

/** Two gauges per page; tap the page button to flip, in the widget. */
const pages = (extra: Partial<WidgetElement> = {}): WidgetElement[] =>
  flag("sys_p", { type: "hstack", spacing: 10, children: [] } as WidgetElement,
    { children: [gauge("disk", "Disk", "#7dcfff", extra), gauge("temp", "Temp", "#e0af68", extra)] },
    { children: [gauge("cpu", "CPU", "#7aa2f7", extra), gauge("ram", "RAM", "#bb9af7", extra)] });
const pageBtn = (fontSize: number): WidgetElement[] =>
  flag("sys_p", { type: "button", label: "", set: { sys_p: "$toggle" }, variant: "plain", fontSize, color: "#7aa2f7" } as WidgetElement,
    { label: "Disk · Temp ⇄" }, { label: "CPU · RAM ⇄" });

function families(bootIso: string): Record<"small" | "medium" | "large", WidgetElement> {
  const uptime = (fontSize: number): WidgetElement => ({
    type: "hstack", spacing: 4, children: [
      { type: "image", systemName: "clock", color: GREY, size: 12 },
      { type: "text", content: "Uptime", fontSize, color: "secondaryLabel" },
      { type: "timer", targetDate: bootIso, counting: "up", showHours: true, fontSize, color: "secondaryLabel" },
    ],
  });
  return {
    small: {
      type: "vstack", padding: 12, spacing: 6, cornerRadius: 16, background: BG,
      children: [...pageBtn(11), ...pages(), uptime(10), stamp("", { fontSize: 10, color: "secondaryLabel" })],
    },
    medium: {
      type: "hstack", padding: 14, spacing: 14, cornerRadius: 16, background: BG,
      children: [
        { type: "vstack", spacing: 4, alignment: "center", children: [...pages(), ...pageBtn(10)] },
        { type: "divider", color: "separator" },
        { type: "vstack", spacing: 4, alignment: "leading", flex: 1, children: [
          { type: "hstack", spacing: 4, children: [
            { type: "image", systemName: "internaldrive", color: "#7aa2f7", size: 12 },
            { type: "text", content: "Disk: {{entry.diskGB}} GB / 512 GB", textStyle: "caption2", color: "secondaryLabel" },
          ]},
          { type: "progress", value: 0, bind: { value: "entry.disk" }, tint: "#7aa2f7", color: "secondaryLabel" },
          { type: "hstack", spacing: 4, children: [
            { type: "image", systemName: "network", color: "#bb9af7", size: 12 },
            { type: "text", content: "Network: {{entry.net}} MB/s", textStyle: "caption2", color: "secondaryLabel", transition: "numeric" },
          ]},
          uptime(11),
          stamp("", { fontSize: 11, color: "secondaryLabel" }),
        ]},
      ],
    },
    large: {
      type: "vstack", padding: 16, spacing: 8, cornerRadius: 16, background: BG,
      children: [
        { type: "hstack", spacing: 8, children: [
          { type: "image", systemName: "desktopcomputer", color: "#7aa2f7", size: 20 },
          { type: "text", content: "System Monitor", textStyle: "headline", color: "label" },
          { type: "spacer" },
          { type: "button", label: "Refresh", action: "refresh_system",
            backgroundColor: "#7aa2f7", color: BG, fontSize: 11, cornerRadius: 6 },
        ]},
        { type: "divider", color: "separator" },
        { type: "hstack", spacing: 12, children: [
          gauge("cpu", "CPU", "#7aa2f7", { flex: 1 }), gauge("ram", "RAM", "#bb9af7", { flex: 1 }),
          gauge("disk", "Disk", "#7dcfff", { flex: 1 }), gauge("temp", "Temp", "#e0af68", { flex: 1 }),
        ]},
        { type: "divider", color: "separator" },
        { type: "text", content: "CPU Usage (last 3 min) · {{entry.at}}", textStyle: "footnote", fontWeight: "semibold", color: "secondaryLabel" },
        { type: "chart", chartType: "line", tint: "#7aa2f7", yMin: 0, yMax: 100, bind: { chartData: "entry.hist" } } as WidgetElement,
        { type: "text", content: "Processes", textStyle: "footnote", fontWeight: "semibold", color: "secondaryLabel" },
        { type: "grid", columns: 2, spacing: 6, rowSpacing: 4, children: [
          { type: "text", content: "node: {{entry.p1}}%", textStyle: "caption2", color: "#7aa2f7" },
          { type: "text", content: "chrome: {{entry.p2}}%", textStyle: "caption2", color: "#bb9af7" },
          { type: "text", content: "rust-analyzer: {{entry.p3}}%", textStyle: "caption2", color: "#7dcfff" },
          { type: "text", content: "Finder: 1.2%", textStyle: "caption2", color: "secondaryLabel" },
        ]},
        { type: "hstack", spacing: 8, children: [uptime(11), { type: "spacer" }, stamp("", { fontSize: 11, color: "secondaryLabel" })] },
      ],
    },
  };
}

const cpuAt = (t: number) => wave(refreshSeed.shift(t), 3 * 60_000, 0.15, 0.85);

function metricsAt(real: number): Args {
  const at = refreshSeed.shift(real);
  const r3 = (v: number) => Math.round(v * 1000) / 1000;
  const cpu = r3(cpuAt(at)), ram = r3(wave(at, 7 * 60_000, 0.55, 0.9, 1)), disk = r3(0.45 + (at % 3_600_000) / 3_600_000 * 0.05);
  const temp = 40 + cpu * 40;
  return {
    cpu, cpuL: `${Math.round(cpu * 100)}%`, ram, ramL: `${Math.round(ram * 100)}%`,
    disk, diskL: `${Math.round(disk * 100)}%`, diskGB: Math.round(disk * 512),
    temp: r3(temp / 100), tempL: `${Math.round(temp)}°C`,
    net: (wave(at, 2 * 60_000, 0.5, 30, 2)).toFixed(1),
    p1: (cpu * 25).toFixed(1), p2: (cpu * 14).toFixed(1), p3: (ram * 7).toFixed(1),
    hist: Array.from({ length: 7 }, (_, i) => ({ label: `-${((6 - i) * STEP) / 1000}s`, value: Math.round(cpuAt(real - (6 - i) * STEP) * 100) })),
  };
}

function buildSystem(): WidgetConfig {
  const now = Date.now();
  return { state: { sys_p: false }, ...ticking("sys", families(new Date(BOOTED).toISOString()), liveTimes(now), metricsAt) };
}

export const system: PresetDef = {
  icon: "\u{1F4BB}",
  name: "System",
  onAction(action, _payload, log) {
    if (action === "refresh_system") log(`System refreshed: demo metrics moved on 90 s (seed ${refreshSeed.bump()})`);
  },
  config: buildSystem(),
  builder: buildSystem,
  intervalMs: LIVE_INTERVAL_MS,
};
