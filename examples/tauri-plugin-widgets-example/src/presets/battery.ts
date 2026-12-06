import type { WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";

/** The iPhone charges by itself: its gauge fills on the device clock (`startAt` / `endAt`)
 *  and "Full in" counts down to the moment it reaches 100%. Low Power is a toggle that works
 *  in the widget (`state.lp`). */
const CHARGE_MS = 2 * 3_600_000;

const lowPower = (fontSize: number): WidgetElement =>
  ({ type: "toggle", label: "Low Power", isOn: false, bind: { isOn: "state.lp" }, set: { lp: "$toggle" }, fontSize, tint: "#fbbf24", color: "secondaryLabel" }) as WidgetElement;

/** Charging from 85% at `now`: full after another 15% of `CHARGE_MS`. */
function buildBattery(): WidgetConfig {
  const now = Date.now();
  const startAt = now - 0.85 * CHARGE_MS, endAt = now + 0.15 * CHARGE_MS;
  const phone = (extra: Partial<WidgetElement>): WidgetElement =>
    ({ type: "gauge", value: 0.85, min: 0, max: 1, startAt, endAt, gaugeStyle: "circular", tint: "#22c55e", label: "iPhone", ...extra }) as WidgetElement;
  const fullIn = (fontSize: number): WidgetElement =>
    ({ type: "timer", targetDate: new Date(endAt).toISOString(), counting: "down", completedText: "Charged", fontSize, color: "#22c55e" } as WidgetElement);
  const fullRow = (fontSize: number): WidgetElement => ({ type: "hstack", spacing: 4, children: [
    { type: "image", systemName: "bolt.fill", color: "#22c55e", size: fontSize },
    { type: "text", content: "Full in", fontSize, color: "secondaryLabel" },
    fullIn(fontSize),
  ] });
  return {
    state: { lp: false },
    // Lock Screen (iOS): a gauge in the circle, a label in the rectangle and inline.
    accessory: {
      type: "zstack",
      children: [
        { type: "gauge", value: 0.85, min: 0, max: 1, currentValueLabel: "85%", label: "", gaugeStyle: "circular",
          tint: "#22c55e", when: { path: "env.accessoryKind", eq: "circular" } },
        { type: "label", text: "Battery 85%", systemName: "battery.100", fontWeight: "semibold",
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
        lowPower(10),
      ],
    },
    medium: {
      type: "hstack", padding: 14, spacing: 14, cornerRadius: 16,
      background: { light: "#F0F0FF", dark: "#0c0c1d" },
      children: [
        phone({}),
        { type: "gauge", value: 0.62, min: 0, max: 1, currentValueLabel: "62%", label: "Watch", gaugeStyle: "circular", tint: "#34d399" },
        { type: "gauge", value: 0.41, min: 0, max: 1, currentValueLabel: "41%", label: "AirPods", gaugeStyle: "circular", tint: "#fbbf24" },
        { type: "divider", color: "separator" },
        { type: "vstack", spacing: 4, alignment: "leading", flex: 1, children: [
          { type: "text", content: "Est. Remaining", textStyle: "caption", color: "secondaryLabel" },
          fullRow(11),
          { type: "text", content: "Watch: 8h 15m", textStyle: "footnote", color: "#34d399" },
          { type: "text", content: "AirPods: 2h 45m", textStyle: "footnote", color: "#fbbf24" },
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
          { type: "gauge", value: 0.62, min: 0, max: 1, currentValueLabel: "62%", label: "Watch", gaugeStyle: "circular", tint: "#34d399", flex: 1 },
          { type: "gauge", value: 0.41, min: 0, max: 1, currentValueLabel: "41%", label: "AirPods", gaugeStyle: "circular", tint: "#fbbf24", flex: 1 },
          { type: "gauge", value: 0.93, min: 0, max: 1, currentValueLabel: "93%", label: "iPad", gaugeStyle: "circular", tint: "#a78bfa", flex: 1 },
        ]},
        lowPower(12),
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
          { type: "text", content: "8h 15m remaining", textStyle: "footnote", color: "secondaryLabel" },
          { type: "hstack", spacing: 6, children: [
            { type: "image", systemName: "airpodspro", color: "#fbbf24", size: 14 },
            { type: "text", content: "AirPods Pro", textStyle: "footnote", color: "#fbbf24" },
          ]},
          { type: "text", content: "2h 45m remaining", textStyle: "footnote", color: "secondaryLabel" },
          { type: "hstack", spacing: 6, children: [
            { type: "image", systemName: "ipad", color: "#a78bfa", size: 14 },
            { type: "text", content: "iPad Air", textStyle: "footnote", color: "#a78bfa" },
          ]},
          { type: "text", content: "10h 20m remaining", textStyle: "footnote", color: "secondaryLabel" },
        ]},
      ],
    },
  };
}

export const battery: PresetDef = {
  icon: "\u{1F50B}",
  name: "Battery",
  onAction(action, _payload, log) {
    if (action === "refresh_battery") log("Battery status refreshed");
  },
  config: buildBattery(),
  builder: buildBattery,
};
