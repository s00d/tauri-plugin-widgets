import type { PresetDef } from "./types";
import type { WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";
import { type Args, flag, steps, ticking, wave } from "./live";

/** Demo social stats that grow by themselves: a timeline entry every hour for the next day
 *  with new totals (no network); tapping a stat or Share goes to the app (`action`). */
const HOUR = 3_600_000;

/** Like today's post: a tap in the widget (`state.soc_like`), no app. */
const like = (fontSize: number): WidgetElement[] =>
  flag("soc_like", { type: "button", label: "", set: { soc_like: "$toggle" }, variant: "plain", fontSize, color: "#ef4444" } as WidgetElement,
    { label: "\u2665 Liked" }, { label: "\u2661 Like" });


const families: Record<string, WidgetElement> = {
  small: {
    type: "vstack", padding: 12, spacing: 8, cornerRadius: 16,
    background: { light: "#F9FAFB", dark: "#18181b" },
    children: [
      { type: "hstack", spacing: 4, children: [
        { type: "label", text: "Social", systemName: "person.2.fill", iconColor: "#a855f7",
          fontSize: 13, fontWeight: "semibold", color: "secondaryLabel" },
        { type: "spacer" },
        ...like(11),
      ]},
      { type: "grid", columns: 2, spacing: 8, rowSpacing: 8, children: [
        { type: "link", action: "view_likes", padding: 8,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "vstack", spacing: 2, alignment: "leading", children: [
            { type: "hstack", children: [
              { type: "spacer" },
              { type: "image", systemName: "heart.fill", color: "#ef4444", size: 12 },
            ]},
            { type: "text", content: "{{arg.likes}}", transition: "numeric", fontSize: 16, fontWeight: "bold", color: "label" },
            { type: "text", content: "Likes", textStyle: "caption2", color: "secondaryLabel" },
          ]},
        ]},
        { type: "link", action: "view_followers", padding: 8,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "vstack", spacing: 2, alignment: "center", children: [
            { type: "image", systemName: "person.2.fill", color: "#3b82f6", size: 12 },
            { type: "text", content: "{{arg.fol}}", transition: "numeric", fontSize: 16, fontWeight: "bold", color: "label" },
            { type: "text", content: "Followers", textStyle: "caption2", color: "secondaryLabel" },
          ]},
        ]},
      ]},
    ],
  },
  medium: {
    type: "hstack", padding: 12, spacing: 10, cornerRadius: 16,
    background: { light: "#F9FAFB", dark: "#18181b" },
    children: [
      { type: "grid", columns: 2, spacing: 8, rowSpacing: 6, children: [
        { type: "vstack", spacing: 2, alignment: "leading", padding: 6,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "hstack", children: [
            { type: "spacer" },
            { type: "image", systemName: "heart.fill", color: "#ef4444", size: 16 },
          ]},
          { type: "text", content: "{{arg.likes}}", transition: "numeric", fontSize: 14, fontWeight: "bold", color: "label" },
          { type: "text", content: "Likes", textStyle: "caption2", color: "secondaryLabel" },
        ]},
        { type: "vstack", spacing: 2, alignment: "center", padding: 6,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "image", systemName: "person.2.fill", color: "#3b82f6", size: 16 },
          { type: "text", content: "{{arg.fol}}", transition: "numeric", fontSize: 14, fontWeight: "bold", color: "label" },
          { type: "text", content: "Followers", textStyle: "caption2", color: "secondaryLabel" },
        ]},
        { type: "vstack", spacing: 2, alignment: "center", padding: 6,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "image", systemName: "eye.fill", color: "#a855f7", size: 16 },
          { type: "text", content: "{{arg.views}}", transition: "numeric", fontSize: 14, fontWeight: "bold", color: "label" },
          { type: "text", content: "Views", textStyle: "caption2", color: "secondaryLabel" },
        ]},
        { type: "vstack", spacing: 2, alignment: "center", padding: 6,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "image", systemName: "bubble.left.fill", color: "#22c55e", size: 16 },
          { type: "text", content: "{{arg.com}}", transition: "numeric", fontSize: 14, fontWeight: "bold", color: "label" },
          { type: "text", content: "Comments", textStyle: "caption2", color: "secondaryLabel" },
        ]},
      ]},
      { type: "chart", chartType: "line", tint: "#a855f7", chartData: [
        { label: "Mon", value: 1200 }, { label: "Tue", value: 1800 }, { label: "Wed", value: 1500 },
        { label: "Thu", value: 2100 }, { label: "Fri", value: 1900 }, { label: "Sat", value: 2400 },
        { label: "Sun", value: 2200 },
      ]},
    ],
  },
  large: {
    type: "vstack", padding: 16, spacing: 10, cornerRadius: 16,
    background: { light: "#F9FAFB", dark: "#18181b" },
    children: [
      // Title over the time: one row of title + time + two buttons is wider than the
      // Widgets Board's 300 px card (the time got squeezed to a 3 px column there).
      { type: "hstack", spacing: 8, children: [
        { type: "vstack", spacing: 0, alignment: "leading", children: [
          // One line that shrinks: next to the stretched Share button it wrapped to two lines
          // on the 344 pt macOS Notification Centre widget and pushed the posts out.
          { type: "text", content: "Social Dashboard", textStyle: "headline", color: "label", lineLimit: 1, minimumScaleFactor: 0.7 },
          { type: "text", content: "{{arg.at}}", textStyle: "caption2", color: "secondaryLabel" },
        ]},
        { type: "spacer" },
        ...like(12),
        { type: "button", label: "Share", action: "share_stats",
          backgroundColor: "#a855f7", color: "#ffffff", fontSize: 11, cornerRadius: 6 },
      ]},
      { type: "grid", columns: 4, spacing: 8, rowSpacing: 8, children: [
        { type: "vstack", spacing: 2, alignment: "leading", padding: 8,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "hstack", children: [
            { type: "spacer" },
            { type: "image", systemName: "heart.fill", color: "#ef4444", size: 18 },
          ]},
          { type: "text", content: "{{arg.likes}}", transition: "numeric", fontSize: 16, fontWeight: "bold", color: "label" },
          { type: "text", content: "Likes", textStyle: "caption2", color: "secondaryLabel", lineLimit: 1, minimumScaleFactor: 0.7 },
        ]},
        { type: "vstack", spacing: 2, alignment: "center", padding: 8,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "image", systemName: "person.2.fill", color: "#3b82f6", size: 18 },
          { type: "text", content: "{{arg.fol}}", transition: "numeric", fontSize: 16, fontWeight: "bold", color: "label" },
          { type: "text", content: "Followers", textStyle: "caption2", color: "secondaryLabel", lineLimit: 1, minimumScaleFactor: 0.7 },
        ]},
        { type: "vstack", spacing: 2, alignment: "center", padding: 8,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "image", systemName: "eye.fill", color: "#a855f7", size: 18 },
          { type: "text", content: "{{arg.views}}", transition: "numeric", fontSize: 16, fontWeight: "bold", color: "label" },
          { type: "text", content: "Views", textStyle: "caption2", color: "secondaryLabel", lineLimit: 1, minimumScaleFactor: 0.7 },
        ]},
        { type: "vstack", spacing: 2, alignment: "center", padding: 8,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "image", systemName: "bubble.left.fill", color: "#22c55e", size: 18 },
          { type: "text", content: "{{arg.com}}", transition: "numeric", fontSize: 16, fontWeight: "bold", color: "label" },
          { type: "text", content: "Comments", textStyle: "caption2", color: "secondaryLabel", lineLimit: 1, minimumScaleFactor: 0.7 },
        ]},
      ]},
      { type: "divider", color: "separator" },
      { type: "text", content: "Engagement (7 days)", textStyle: "footnote", fontWeight: "semibold", color: "secondaryLabel" },
      { type: "chart", chartType: "line", tint: "#a855f7", chartData: [
        { label: "Mon", value: 1200 }, { label: "Tue", value: 1800 }, { label: "Wed", value: 1500 },
        { label: "Thu", value: 2100 }, { label: "Fri", value: 1900 }, { label: "Sat", value: 2400 },
        { label: "Sun", value: 2200 },
      ]},
      { type: "text", content: "Top Posts", textStyle: "footnote", fontWeight: "semibold", color: "secondaryLabel" },
      { type: "hstack", spacing: 8, children: [
        { type: "text", content: "1.", fontSize: 12, fontWeight: "bold", color: "#fbbf24" },
        { type: "text", content: "New product launch \u2014 4.2K likes", textStyle: "footnote", color: "label", flex: 1, alignment: "leading" },
      ]},
      { type: "hstack", spacing: 8, children: [
        { type: "text", content: "2.", fontSize: 12, fontWeight: "bold", color: "#94a3b8" },
        { type: "text", content: "Behind the scenes \u2014 2.8K likes", textStyle: "footnote", color: "label", flex: 1, alignment: "leading" },
      ]},
    ],
  },
};

/** Counters that only grow: demo totals at `at` (a slow climb plus a daily rhythm). */
function argsAt(at: number): Args {
  const h = (at - Date.UTC(2026, 0, 1)) / HOUR;
  const k = (n: number) => (n >= 10_000 ? `${(n / 1000).toFixed(1)}K` : n.toLocaleString("en-US"));
  const grow = (base: number, perHour: number, phase: number) => Math.round(base + perHour * h + wave(at, 24 * HOUR, 0, perHour * 6, phase));
  return {
    likes: k(grow(9_000, 1.1, 0)), fol: k(grow(6_200, 0.33, 1)), views: k(grow(30_000, 2.7, 2)), com: k(grow(250, 0.02, 3)),
    at: new Date(at).toLocaleTimeString("en-US", { hour: "numeric" }),
  };
}

function build(): WidgetConfig {
  return { state: { soc_like: false }, ...ticking("soc", families, steps(Date.now(), HOUR, 25), argsAt) };
}

export const social: PresetDef = {
  icon: "\u{1F465}",
  name: "Social",
  onAction(action, _payload, log) {
    switch (action) {
      case "share_stats": log("Stats shared!"); break;
      case "view_likes": log("Viewing likes..."); break;
      case "view_followers": log("Viewing followers..."); break;
    }
  },
  config: build(),
  builder: build,
  intervalMs: HOUR,
};
