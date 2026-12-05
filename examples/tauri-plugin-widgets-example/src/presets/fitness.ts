import type { ColorString, WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";
import { cycle, midnight } from "./live";

/** Water glasses live in widget state (`fit_w`): "+1 glass" counts in-process (no app),
 *  and after the goal the same button resets to 0. */
const GOAL = 8;
const water = (extra: object = {}): WidgetElement =>
  ({ type: "progress", value: 0, total: GOAL, bind: { value: "state.fit_w" }, tint: "#ffe66d", ...extra }) as WidgetElement;
/** In the large layout only (small / medium have no room for another row). */
const waterBtn = (fontSize: number): WidgetElement[] => [
  { type: "button", label: "+1 glass", set: { fit_w: "$inc" }, when: { path: "state.fit_w", lt: GOAL },
    backgroundColor: "#4ecdc4", color: "#ffffff", fontSize, cornerRadius: 6 },
  { type: "button", label: "Reset water", set: { fit_w: 0 }, when: { not: { path: "state.fit_w", lt: GOAL } },
    backgroundColor: "#4ecdc4", color: "#ffffff", fontSize, cornerRadius: 6 },
];

/** Tap the water bar to add a glass (wraps to 0 after the goal), in the widget. */
const waterTap = (extra: object): WidgetElement[] =>
  cycle("fit_w", 0, GOAL, { type: "link", children: [water(extra)] } as WidgetElement);

/** Layouts for the day of `now`: the day ring fills 07:00 → 22:00 and the reset timer counts
 *  to midnight on the device; the midnight entry starts the next day. */
function layouts(now: Date): Pick<WidgetConfig, "small" | "medium" | "large"> {
  const at = (h: number) => new Date(now.getFullYear(), now.getMonth(), now.getDate(), h).getTime();
  const reset = (fontSize: number): WidgetElement => ({
    type: "timer", targetDate: midnight(now).toISOString(), counting: "down", showHours: true,
    completedText: "New day", fontSize, color: "secondaryLabel",
  });
  const dayBar = (label: string, tint: ColorString = "#34d399"): WidgetElement =>
    ({ type: "progress", value: 0, startAt: at(7), endAt: at(22), tint, label, color: "secondaryLabel" });
  return {
    small: {
      type: "vstack", padding: 12, spacing: 8, cornerRadius: 16,
      background: { light: "#FFF5F5", dark: "#0d1117" },
      children: [
        { type: "hstack", spacing: 4, children: [
          { type: "text", content: "Activity", textStyle: "subheadline", fontWeight: "semibold", color: "label" },
          { type: "spacer" },
          reset(10),
        ]},
        { type: "gauge", value: 0.72, min: 0, max: 1, currentValueLabel: "72%", label: "Steps", gaugeStyle: "circular", tint: "#ff6b6b" },
        { type: "hstack", spacing: 8, children: [
          { type: "progress", value: 0.45, barStyle: "linear", tint: "#4ecdc4", label: "Calories", color: "secondaryLabel" },
          ...waterTap({ barStyle: "linear", label: "Water", color: "secondaryLabel" }),
        ]},
      ],
    },
    medium: {
      type: "hstack", padding: 14, spacing: 16, cornerRadius: 16,
      background: { light: "#FFF5F5", dark: "#0d1117" },
      children: [
        { type: "vstack", spacing: 6, alignment: "center", children: [
          { type: "gauge", value: 0.72, min: 0, max: 1, currentValueLabel: "72%", label: "Steps", gaugeStyle: "circular", tint: "#ff6b6b" },
          { type: "text", content: "7,200 / 10,000", textStyle: "caption2", color: "secondaryLabel" },
        ]},
        { type: "divider", color: "separator" },
        { type: "vstack", spacing: 6, flex: 1, children: [
          { type: "progress", value: 0.45, tint: "#4ecdc4", label: "Calories: 450 / 1000", color: "secondaryLabel" },
          ...waterTap({ label: `Water: {{state.fit_w}} / ${GOAL} glasses (tap +1)`, color: "secondaryLabel" }),
          dayBar("Active day 7:00–22:00"),
        ]},
      ],
    },
    large: {
      type: "vstack", padding: 16, spacing: 10, cornerRadius: 16,
      background: { light: "#FFF5F5", dark: "#0d1117" },
      children: [
        // Header: icon, title over its reset timer, Sync. The water button sits under its gauge
        // (five items in one line wrapped the title mid-word on a 285 dp host).
        { type: "hstack", spacing: 8, children: [
          { type: "image", systemName: "figure.run", color: "#ff6b6b", size: 24 },
          { type: "vstack", spacing: 0, alignment: "leading", children: [
            { type: "text", content: "Today's Activity", textStyle: "title3", fontWeight: "bold", color: "label", lineLimit: 1 },
            reset(11),
          ]},
          { type: "spacer" },
          { type: "button", label: "Sync", action: "sync_fitness", backgroundColor: "#ff6b6b", color: "#ffffff", fontSize: 12, cornerRadius: 6 },
        ]},
        { type: "divider", color: "separator" },
        { type: "hstack", spacing: 12, children: [
          { type: "gauge", value: 0.72, min: 0, max: 1, currentValueLabel: "72%", label: "Steps", gaugeStyle: "circular", tint: "#ff6b6b", flex: 1 },
          { type: "gauge", value: 0.45, min: 0, max: 1, currentValueLabel: "45%", label: "Calories", gaugeStyle: "circular", tint: "#4ecdc4", flex: 1 },
          { type: "vstack", spacing: 4, alignment: "center", flex: 1, children: [
            { type: "gauge", value: 0, min: 0, max: GOAL, bind: { value: "state.fit_w" }, currentValueLabel: `{{state.fit_w}}/${GOAL}`, label: "Water", gaugeStyle: "circular", tint: "#ffe66d" },
            ...waterBtn(12),
          ]},
        ]},
        { type: "divider", color: "separator" },
        { type: "vstack", spacing: 6, children: [
          { type: "progress", value: 0.33, tint: "#a78bfa", label: "Exercise: 20 / 60 min", color: "secondaryLabel" },
          dayBar("Active day 7:00–22:00"),
        ]},
        { type: "chart", chartType: "area", tint: "#ff6b6b", chartData: [
          { label: "Mon", value: 8500 }, { label: "Tue", value: 6200 }, { label: "Wed", value: 9800 },
          { label: "Thu", value: 7100 }, { label: "Fri", value: 10200 }, { label: "Sat", value: 4300 },
          { label: "Sun", value: 7200 },
        ]},
      ],
    },
  };
}

function buildFitness(): WidgetConfig {
  const now = new Date();
  const next = midnight(now);
  return { state: { fit_w: 7 }, ...layouts(now), entries: [{ at: next.getTime(), ...layouts(next) }] };
}

export const fitness: PresetDef = {
  icon: "\u{1F3C3}",
  name: "Fitness",
  onAction(action, _payload, log) {
    if (action === "sync_fitness") log("Fitness data synced successfully");
  },
  config: buildFitness(),
  builder: buildFitness,
};
