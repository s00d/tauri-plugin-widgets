import type { ColorString, WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";
import { type Args, LIVE_INTERVAL_MS, TICK_MS, liveTimes, seed, stamp, ticking, wave } from "./live";

/** The iPhone charges by itself, 1% an entry (`liveTimes`, one per `TICK_MS`) from 60% to
 *  100% and over again (a test bench); "Full in" counts down on the device to the moment it
 *  reaches 100%; the other devices drain on a demo curve. Low Power is a toggle that works
 *  in the widget (`state.lp`); Refresh moves the readings on at once. */
/** Entries from 60% to 99%. */
const CYCLE_S = 40;
const refreshSeed = seed(7 * TICK_MS);

const lowPower = (fontSize: number): WidgetElement =>
  ({ type: "toggle", label: "Low Power", isOn: false, bind: { isOn: "state.lp" }, set: { lp: "$toggle" }, fontSize, tint: "#fbbf24", color: "secondaryLabel" }) as WidgetElement;

/** Readings at `at`: the iPhone's charge (and when it is full), the others' levels. */
function readingsAt(real: number): Args {
  const at = refreshSeed.shift(real);
  const s = Math.floor(at / TICK_MS) % CYCLE_S;
  const pct = 60 + s;
  const dev = (key: string, lo: number, hi: number, phase: number): Args => {
    const v = wave(at, 4 * 60_000, lo, hi, phase);
    return { [key]: Math.round(v * 1000) / 1000, [`${key}L`]: `${(v * 100).toFixed(1)}%` };
  };
  return {
    ph: pct / 100, phL: `${pct}%`, full: new Date(real + (CYCLE_S - s) * TICK_MS).toISOString(),
    ...dev("w", 0.5, 0.75, 0), ...dev("a", 0.3, 0.55, 2), ...dev("i", 0.85, 0.99, 4),
  };
}

const gauge = (key: string, label: string, tint: ColorString, extra: Partial<WidgetElement> = {}): WidgetElement =>
  ({ type: "gauge", value: 0, min: 0, max: 1, bind: { value: `entry.${key}` }, currentValueLabel: `{{entry.${key}L}}`, gaugeStyle: "circular", tint, label, ...extra }) as WidgetElement;

function buildBattery(): WidgetConfig {
  const phone = (extra: Partial<WidgetElement>): WidgetElement => gauge("ph", "iPhone", "#22c55e", extra);
  const fullIn = (fontSize: number): WidgetElement =>
    ({ type: "timer", targetDate: "{{entry.full}}", counting: "down", completedText: "Charged", fontSize, color: "#22c55e" } as WidgetElement);
  const fullRow = (fontSize: number): WidgetElement => ({ type: "hstack", spacing: 4, children: [
    { type: "image", systemName: "bolt.fill", color: "#22c55e", size: fontSize },
    { type: "text", content: "Full in", fontSize, color: "secondaryLabel" },
    fullIn(fontSize),
  ] });
  return { state: { lp: false }, ...ticking("bat", {
    // Lock Screen (iOS): a gauge in the circle, a label in the rectangle and inline.
    accessory: {
      type: "zstack",
      children: [
        { ...gauge("ph", "", "#22c55e"), when: { path: "env.accessoryKind", eq: "circular" } } as WidgetElement,
        { type: "label", text: "Battery {{entry.phL}}", systemName: "battery.100", fontWeight: "semibold",
          when: { path: "env.accessoryKind", ne: "circular" } },
      ],
    },
    small: {
      type: "vstack", padding: 10, spacing: 4, cornerRadius: 16,
      background: { light: "#F0F0FF", dark: "#0c0c1d" },
      children: [
        { type: "label", text: "Battery", systemName: "battery.100", iconColor: "#22c55e",
          fontSize: 12, fontWeight: "semibold", color: "secondaryLabel" },
        phone({ label: "" }),
        fullRow(10),
        stamp("", { fontSize: 10, color: "secondaryLabel" }),
        lowPower(10),
      ],
    },
    medium: {
      type: "hstack", padding: 14, spacing: 14, cornerRadius: 16,
      background: { light: "#F0F0FF", dark: "#0c0c1d" },
      children: [
        phone({}),
        gauge("w", "Watch", "#34d399"),
        gauge("a", "AirPods", "#fbbf24"),
        { type: "divider", color: "separator" },
        { type: "vstack", spacing: 4, alignment: "leading", flex: 1, children: [
          { type: "text", content: "Est. Remaining", textStyle: "caption", color: "secondaryLabel" },
          fullRow(11),
          { type: "text", content: "Watch: {{entry.wL}}", textStyle: "footnote", color: "#34d399" },
          { type: "text", content: "AirPods: {{entry.aL}}", textStyle: "footnote", color: "#fbbf24" },
          stamp("", { fontSize: 11, color: "secondaryLabel" }),
          lowPower(11),
        ]},
      ],
    },
    large: {
      type: "vstack", padding: 16, spacing: 10, cornerRadius: 16,
      background: { light: "#F0F0FF", dark: "#0c0c1d" },
      children: [
        { type: "hstack", spacing: 8, children: [
          { type: "image", systemName: "battery.100", color: "#22c55e", size: 20 },
          { type: "text", content: "Battery Status", textStyle: "headline", color: "label" },
          { type: "spacer" },
          { type: "button", label: "Refresh", action: "refresh_battery",
            backgroundColor: "#6366f1", color: "#ffffff", fontSize: 11, cornerRadius: 6 },
        ]},
        { type: "divider", color: "separator" },
        { type: "hstack", spacing: 12, children: [
          phone({ flex: 1 }),
          gauge("w", "Watch", "#34d399", { flex: 1 }),
          gauge("a", "AirPods", "#fbbf24", { flex: 1 }),
          gauge("i", "iPad", "#a78bfa", { flex: 1 }),
        ]},
        { type: "hstack", spacing: 8, children: [lowPower(12), { type: "spacer" }, stamp("", { fontSize: 12, color: "secondaryLabel" })] },
        { type: "divider", color: "separator" },
        { type: "grid", columns: 2, spacing: 8, rowSpacing: 6, children: [
          { type: "hstack", spacing: 6, children: [
            { type: "image", systemName: "iphone", color: "#a78bfa", size: 14 },
            { type: "text", content: "iPhone 15 Pro", textStyle: "footnote", color: "#a78bfa" },
          ]},
          fullRow(12),
          { type: "hstack", spacing: 6, children: [
            { type: "image", systemName: "applewatch", color: "#34d399", size: 14 },
            { type: "text", content: "Apple Watch", textStyle: "footnote", color: "#34d399" },
          ]},
          { type: "text", content: "{{entry.wL}} left", textStyle: "footnote", color: "secondaryLabel" },
          { type: "hstack", spacing: 6, children: [
            { type: "image", systemName: "airpodspro", color: "#fbbf24", size: 14 },
            { type: "text", content: "AirPods Pro", textStyle: "footnote", color: "#fbbf24" },
          ]},
          { type: "text", content: "{{entry.aL}} left", textStyle: "footnote", color: "secondaryLabel" },
          { type: "hstack", spacing: 6, children: [
            { type: "image", systemName: "ipad", color: "#a78bfa", size: 14 },
            { type: "text", content: "iPad Air", textStyle: "footnote", color: "#a78bfa" },
          ]},
          { type: "text", content: "{{entry.iL}} left", textStyle: "footnote", color: "secondaryLabel" },
        ]},
      ],
    },
  }, liveTimes(Date.now()), readingsAt) };
}

export const battery: PresetDef = {
  icon: "\u{1F50B}",
  name: "Battery",
  onAction(action, _payload, log) {
    if (action === "refresh_battery") log(`Battery refreshed: demo readings moved on 7 entries (seed ${refreshSeed.bump()})`);
  },
  config: buildBattery(),
  builder: buildBattery,
  intervalMs: LIVE_INTERVAL_MS,
};
