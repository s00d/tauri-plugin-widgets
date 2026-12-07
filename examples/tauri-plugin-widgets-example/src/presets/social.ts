import type { PresetDef } from "./types";
import type { WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";
import { type Args, LIVE_INTERVAL_MS, flag, liveTimes, stamp, ticking, wave } from "./live";

/** Demo social stats that grow by themselves: a timeline entry per `TICK_MS` (`liveTimes`)
 *  with new totals (no network); tapping a stat or Share goes to the app (`action`). */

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
      stamp("", { textStyle: "caption2", color: "secondaryLabel" }),
      { type: "grid", columns: 2, spacing: 8, rowSpacing: 8, children: [
        { type: "link", action: "view_likes", padding: 8,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "vstack", spacing: 2, alignment: "leading", children: [
            { type: "hstack", children: [
              { type: "spacer" },
              { type: "image", systemName: "heart.fill", color: "#ef4444", size: 12 },
            ]},
            { type: "text", content: "{{entry.likes}}", transition: "numeric", fontSize: 16, fontWeight: "bold", color: "label", lineLimit: 1, minimumScaleFactor: 0.6 },
            { type: "text", content: "Likes", textStyle: "caption2", color: "secondaryLabel" },
          ]},
        ]},
        { type: "link", action: "view_followers", padding: 8,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "vstack", spacing: 2, alignment: "center", children: [
            { type: "image", systemName: "person.2.fill", color: "#3b82f6", size: 12 },
            { type: "text", content: "{{entry.fol}}", transition: "numeric", fontSize: 16, fontWeight: "bold", color: "label", lineLimit: 1, minimumScaleFactor: 0.6 },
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
          { type: "text", content: "{{entry.likes}}", transition: "numeric", fontSize: 14, fontWeight: "bold", color: "label", lineLimit: 1, minimumScaleFactor: 0.6 },
          { type: "text", content: "Likes", textStyle: "caption2", color: "secondaryLabel" },
        ]},
        { type: "vstack", spacing: 2, alignment: "center", padding: 6,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "image", systemName: "person.2.fill", color: "#3b82f6", size: 16 },
          { type: "text", content: "{{entry.fol}}", transition: "numeric", fontSize: 14, fontWeight: "bold", color: "label", lineLimit: 1, minimumScaleFactor: 0.6 },
          { type: "text", content: "Followers", textStyle: "caption2", color: "secondaryLabel" },
        ]},
        { type: "vstack", spacing: 2, alignment: "center", padding: 6,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "image", systemName: "eye.fill", color: "#a855f7", size: 16 },
          { type: "text", content: "{{entry.views}}", transition: "numeric", fontSize: 14, fontWeight: "bold", color: "label", lineLimit: 1, minimumScaleFactor: 0.6 },
          { type: "text", content: "Views", textStyle: "caption2", color: "secondaryLabel" },
        ]},
        { type: "vstack", spacing: 2, alignment: "center", padding: 6,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "image", systemName: "bubble.left.fill", color: "#22c55e", size: 16 },
          { type: "text", content: "{{entry.com}}", transition: "numeric", fontSize: 14, fontWeight: "bold", color: "label", lineLimit: 1, minimumScaleFactor: 0.6 },
          { type: "text", content: "Comments", textStyle: "caption2", color: "secondaryLabel" },
        ]},
      ]},
      { type: "vstack", spacing: 4, children: [
        { type: "chart", chartType: "line", tint: "#a855f7", chartData: [
          { label: "Mon", value: 1200 }, { label: "Tue", value: 1800 }, { label: "Wed", value: 1500 },
          { label: "Thu", value: 2100 }, { label: "Fri", value: 1900 }, { label: "Sat", value: 2400 },
          { label: "Sun", value: 2200 },
        ]},
        stamp("", { textStyle: "caption2", color: "secondaryLabel" }),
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
          stamp("", { textStyle: "caption2", color: "secondaryLabel" }),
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
          { type: "text", content: "{{entry.likes}}", transition: "numeric", fontSize: 16, fontWeight: "bold", color: "label", lineLimit: 1, minimumScaleFactor: 0.6 },
          { type: "text", content: "Likes", textStyle: "caption2", color: "secondaryLabel", lineLimit: 1, minimumScaleFactor: 0.7 },
        ]},
        { type: "vstack", spacing: 2, alignment: "center", padding: 8,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "image", systemName: "person.2.fill", color: "#3b82f6", size: 18 },
          { type: "text", content: "{{entry.fol}}", transition: "numeric", fontSize: 16, fontWeight: "bold", color: "label", lineLimit: 1, minimumScaleFactor: 0.6 },
          { type: "text", content: "Followers", textStyle: "caption2", color: "secondaryLabel", lineLimit: 1, minimumScaleFactor: 0.7 },
        ]},
        { type: "vstack", spacing: 2, alignment: "center", padding: 8,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "image", systemName: "eye.fill", color: "#a855f7", size: 18 },
          { type: "text", content: "{{entry.views}}", transition: "numeric", fontSize: 16, fontWeight: "bold", color: "label", lineLimit: 1, minimumScaleFactor: 0.6 },
          { type: "text", content: "Views", textStyle: "caption2", color: "secondaryLabel", lineLimit: 1, minimumScaleFactor: 0.7 },
        ]},
        { type: "vstack", spacing: 2, alignment: "center", padding: 8,
          background: { light: "#F3F4F6", dark: "#27272a" }, cornerRadius: 8, children: [
          { type: "image", systemName: "bubble.left.fill", color: "#22c55e", size: 18 },
          { type: "text", content: "{{entry.com}}", transition: "numeric", fontSize: 16, fontWeight: "bold", color: "label", lineLimit: 1, minimumScaleFactor: 0.6 },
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

/** Counters that only grow: demo totals at `at`, counted from today's midnight (a climb of
 *  a few a second plus a rhythm; full numbers, so every step shows). */
function argsAt(at: number): Args {
  const d = new Date(at);
  const s = (at - new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()) / 1000;
  const n = (base: number, perSec: number, phase: number) => Math.round(base + perSec * s + wave(at, 5 * 60_000, 0, perSec * 30, phase)).toLocaleString("en-US");
  return { likes: n(9_000, 1.3, 0), fol: n(6_200, 0.4, 1), views: n(30_000, 3.1, 2), com: n(250, 0.11, 3) };
}

function build(): WidgetConfig {
  return { state: { soc_like: false }, ...ticking("soc", families, liveTimes(Date.now()), argsAt) };
}

export const social: PresetDef = {
  icon: "\u{1F465}",
  name: "Social",
  onAction(action, _payload, log) {
    switch (action) {
      case "share_stats": log("Share tapped (demo: nothing is sent)"); break;
      case "view_likes": log("Likes tapped (demo: no likes screen)"); break;
      case "view_followers": log("Followers tapped (demo: no followers screen)"); break;
    }
  },
  config: build(),
  builder: build,
  intervalMs: LIVE_INTERVAL_MS,
};
