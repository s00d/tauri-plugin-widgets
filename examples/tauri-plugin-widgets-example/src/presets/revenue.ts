import type { WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";
import { flag, steps, ticking, wave } from "./live";

/** Today's demo revenue climbs by itself (an entry every hour for the next day), the month
 *  bar fills on the device clock, and a tap switches week / month in the widget (`rev_m`). */
const HOUR = 3_600_000;
/** Revenue green: the pale dark-mode tint is unreadable on the light background. */
const GREEN = { light: "#15803d", dark: "#a6e3a1" } as const;

/** Week / month headline: tap to switch, in the widget. */
const period = (fontSize: number): WidgetElement[] => [
  ...flag("rev_m", { type: "button", label: "", set: { rev_m: "$toggle" }, variant: "plain", fontSize: 12, color: "secondaryLabel" } as WidgetElement,
    { label: "This month ▾" }, { label: "This week ▾" }),
  ...flag("rev_m", { type: "text", content: "", fontSize, fontWeight: "bold", color: GREEN, transition: "numeric" } as WidgetElement,
    { content: "$48,920" }, { content: "$12,450" }),
];
const today: WidgetElement = { type: "text", content: "Today {{arg.today}} · {{arg.at}}", textStyle: "caption2", color: GREEN, transition: "numeric" };

function families(now: Date): Record<"small" | "medium" | "large" | "extraLarge", WidgetElement> {
  const monthBar: WidgetElement = {
    type: "progress", value: 0, tint: { light: "#6366f1", dark: "#89b4fa" }, color: "secondaryLabel", label: "Month elapsed",
    startAt: new Date(now.getFullYear(), now.getMonth(), 1).getTime(), endAt: new Date(now.getFullYear(), now.getMonth() + 1, 1).getTime(),
  };
  return {
    small: {
      type: "vstack", padding: 10, spacing: 3, cornerRadius: 16,
      background: { light: "#F5F3FF", dark: "#1e1e2e" },
      children: [
        ...period(22),
        today,
        { type: "chart", chartType: "bar", tint: { light: "#6366f1", dark: "#89b4fa" }, chartData: [
          { label: "Mon", value: 120 }, { label: "Tue", value: 180, color: "#a6e3a1" },
          { label: "Wed", value: 90 }, { label: "Thu", value: 210, color: "#a6e3a1" }, { label: "Fri", value: 160 },
        ]},
      ],
    },
    medium: {
      type: "hstack", padding: 14, spacing: 16, cornerRadius: 16,
      background: { light: "#F5F3FF", dark: "#1e1e2e" },
      children: [
        { type: "vstack", spacing: 4, alignment: "leading", flex: 1, children: [
          ...period(30),
          today,
          { type: "spacer" },
          monthBar,
        ]},
        { type: "chart", chartType: "bar", tint: { light: "#6366f1", dark: "#89b4fa" }, chartData: [
          { label: "Mon", value: 120 }, { label: "Tue", value: 180, color: "#a6e3a1" },
          { label: "Wed", value: 90 }, { label: "Thu", value: 210, color: "#a6e3a1" },
          { label: "Fri", value: 160 }, { label: "Sat", value: 95 }, { label: "Sun", value: 70 },
        ]},
      ],
    },
    large: {
      type: "vstack", padding: 14, spacing: 6, cornerRadius: 16,
      background: { light: "#F5F3FF", dark: "#1e1e2e" },
      children: [
        { type: "hstack", spacing: 8, children: [
          { type: "text", content: "Revenue Dashboard", textStyle: "headline", color: "label" },
          { type: "spacer" },
          { type: "button", label: "Export", action: "export_report",
            backgroundColor: { light: "#6366f1", dark: "#89b4fa" }, color: { light: "#ffffff", dark: "#1e1e2e" }, fontSize: 11, cornerRadius: 6 },
        ]},
        { type: "grid", columns: 3, spacing: 8, rowSpacing: 8, children: [
          { type: "vstack", spacing: 2, alignment: "center", padding: 6,
            background: { light: "#EDE9FE", dark: "#313244" }, cornerRadius: 8, children: [
            { type: "text", content: "Revenue", textStyle: "caption2", color: "secondaryLabel" },
            { type: "text", content: "$12,450", fontSize: 18, fontWeight: "bold", color: GREEN },
          ]},
          { type: "vstack", spacing: 2, alignment: "center", padding: 6,
            background: { light: "#EDE9FE", dark: "#313244" }, cornerRadius: 8, children: [
            { type: "text", content: "Expenses", textStyle: "caption2", color: "secondaryLabel" },
            { type: "text", content: "$4,210", fontSize: 18, fontWeight: "bold", color: "#f38ba8" },
          ]},
          { type: "vstack", spacing: 2, alignment: "center", padding: 6,
            background: { light: "#EDE9FE", dark: "#313244" }, cornerRadius: 8, children: [
            { type: "text", content: "Profit", textStyle: "caption2", color: "secondaryLabel" },
            { type: "text", content: "$8,240", fontSize: 18, fontWeight: "bold", color: { light: "#6366f1", dark: "#89b4fa" } },
          ]},
        ]},
        monthBar,
        { type: "divider", color: "separator" },
        { type: "text", content: "Weekly Revenue", textStyle: "footnote", fontWeight: "semibold", color: "secondaryLabel" },
        { type: "chart", chartType: "bar", tint: { light: "#6366f1", dark: "#89b4fa" }, chartData: [
          { label: "Mon", value: 120 }, { label: "Tue", value: 180, color: "#a6e3a1" },
          { label: "Wed", value: 90 }, { label: "Thu", value: 210, color: "#a6e3a1" },
          { label: "Fri", value: 160 }, { label: "Sat", value: 95 }, { label: "Sun", value: 70 },
        ]},
        { type: "hstack", spacing: 12, children: [
          { type: "vstack", spacing: 4, flex: 1, children: [
            { type: "text", content: "By Category", textStyle: "footnote", fontWeight: "semibold", color: "secondaryLabel" },
            { type: "chart", chartType: "pie", chartData: [
              { label: "SaaS", value: 45, color: "#6366f1" },
              { label: "Services", value: 30, color: "#a6e3a1" },
              { label: "Products", value: 25, color: "#f38ba8" },
            ]},
          ]},
          { type: "vstack", spacing: 4, flex: 1, children: [
            { type: "text", content: "Monthly Trend", textStyle: "footnote", fontWeight: "semibold", color: "secondaryLabel" },
            { type: "chart", chartType: "area", tint: "#a6e3a1", chartData: [
              { label: "W1", value: 9800 }, { label: "W2", value: 10500 },
              { label: "W3", value: 11200 }, { label: "W4", value: 12450 },
            ]},
          ]},
        ]},
      ],
    },
    // `.systemExtraLarge`: KPIs and the week side by side, the trend below.
    extraLarge: {
      type: "vstack", padding: 18, spacing: 12, cornerRadius: 16,
      background: { light: "#F5F3FF", dark: "#1e1e2e" },
      children: [
        { type: "hstack", spacing: 8, children: [
          { type: "text", content: "Revenue Dashboard", textStyle: "title3", fontWeight: "bold", color: "label" },
          { type: "spacer" },
          { type: "button", label: "Export", action: "export_report",
            backgroundColor: { light: "#6366f1", dark: "#89b4fa" }, color: { light: "#ffffff", dark: "#1e1e2e" }, fontSize: 12, cornerRadius: 6 },
        ]},
        { type: "hstack", spacing: 16, children: [
          { type: "vstack", spacing: 8, flex: 1, children: [
            { type: "text", content: "Revenue $12,450", fontSize: 18, fontWeight: "bold", color: GREEN },
            { type: "text", content: "Expenses $4,210", fontSize: 18, fontWeight: "bold", color: "#f38ba8" },
            { type: "text", content: "Profit $8,240", fontSize: 18, fontWeight: "bold", color: { light: "#6366f1", dark: "#89b4fa" } },
            today,
            monthBar,
          ]},
          { type: "chart", chartType: "bar", flex: 2, tint: { light: "#6366f1", dark: "#89b4fa" }, chartData: [
            { label: "Mon", value: 120 }, { label: "Tue", value: 180, color: "#a6e3a1" },
            { label: "Wed", value: 90 }, { label: "Thu", value: 210, color: "#a6e3a1" },
            { label: "Fri", value: 160 }, { label: "Sat", value: 95 }, { label: "Sun", value: 70 },
          ]},
        ]},
        { type: "chart", chartType: "area", tint: "#a6e3a1", chartData: [
          { label: "W1", value: 9800 }, { label: "W2", value: 10500 },
          { label: "W3", value: 11200 }, { label: "W4", value: 12450 },
        ]},
      ],
    },
  };
}

/** Revenue so far today at `at`: a demo curve that only grows through the day. */
function todayAt(at: number) {
  const d = new Date(at);
  const start = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  let sum = 0;
  for (let t = start; t <= at; t += HOUR) sum += wave(t, 9 * HOUR, 20, 140);
  return {
    today: `$${Math.round(sum).toLocaleString("en-US")}`,
    at: d.toLocaleTimeString("en-US", { hour: "numeric" }),
  };
}

function buildRevenue(): WidgetConfig {
  const now = new Date();
  return { state: { rev_m: false }, ...ticking("rev", families(now), steps(now.getTime(), HOUR, 25), todayAt) };
}

export const revenue: PresetDef = {
  icon: "\u{1F4CA}",
  name: "Revenue",
  onAction(action, _payload, log) {
    if (action === "export_report") log("Revenue report exported");
  },
  config: buildRevenue(),
  builder: buildRevenue,
  intervalMs: HOUR,
};
