import type { WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";
import { flag } from "./live";

const MUTED = { light: "#64748b", dark: "#94a3b8" } as const;
const INK = { light: "#0f172a", dark: "#f1f5f9" } as const;

/** "Active 12 minutes ago", counted on the device (a relative date). */
const active = (iso: string, fontSize: number): WidgetElement => ({ type: "hstack", spacing: 4, children: [
  { type: "shape", shapeType: "circle", fill: "#22c55e", size: 6 },
  { type: "text", content: "Active", fontSize, color: MUTED },
  { type: "date", date: iso, dateStyle: "relative", fontSize, color: MUTED },
] });
/** Follow: a tap in the widget (`state.up_f`), no app. */
const follow = (fontSize: number): WidgetElement[] =>
  flag("up_f", { type: "button", label: "", set: { up_f: "$toggle" }, fontSize, cornerRadius: 8, color: "#ffffff" } as WidgetElement,
    { label: "Following \u2713", backgroundColor: "#22c55e" }, { label: "Follow", backgroundColor: { light: "#667eea", dark: "#764ba2" } });

/** Initials badge — container centers text inside the circle (text+clip alone sat top-leading). */
function initialsAvatar(size: number, fontSize: number): WidgetElement {
  return {
    type: "container",
    contentAlignment: "center",
    frame: { width: size, height: size },
    cornerRadius: size / 2,
    clipShape: "circle",
    background: {
      gradientType: "linear",
      colors: ["#667eea", "#764ba2"],
      direction: "topLeadingToBottomTrailing",
    },
    children: [
      {
        type: "text",
        content: "AK",
        fontSize,
        fontWeight: "bold",
        color: "#ffffff",
        alignment: "center",
      },
    ],
  };
}

/** Last seen 12 minutes before the preset was built: the "ago" grows on the device. */
function buildProfile(): WidgetConfig {
  const seen = new Date(Date.now() - 12 * 60_000).toISOString();
  return {
    state: { up_f: false },
    small: {
      type: "vstack", padding: 14, spacing: 10, cornerRadius: 16,
      background: { light: "#F8F9FA", dark: "#1C1C1E" },
      children: [
        // Tap the name row to follow / unfollow, in the widget.
        { type: "link", set: { up_f: "$toggle" }, children: [
          { type: "hstack", spacing: 10, children: [
            initialsAvatar(44, 16),
            { type: "vstack", spacing: 2, alignment: "leading", flex: 1, children: [
              ...flag("up_f", { type: "text", content: "", textStyle: "headline", color: INK } as WidgetElement, { content: "Alex Kim \u2713" }, { content: "Alex Kim" }),
              active(seen, 10),
            ]},
          ]},
        ]},
        { type: "hstack", spacing: 4, children: [
          { type: "vstack", spacing: 0, alignment: "center", flex: 1, children: [
            { type: "text", content: "142", fontSize: 18, fontWeight: "bold", lineLimit: 1, minimumScaleFactor: 0.6, color: { light: "#0f172a", dark: "#f1f5f9" } },
            { type: "text", content: "Posts", textStyle: "caption2", color: { light: "#64748b", dark: "#94a3b8" }, lineLimit: 1, minimumScaleFactor: 0.7 },
          ]},
          { type: "vstack", spacing: 0, alignment: "center", flex: 1, children: [
            { type: "text", content: "8.2K", fontSize: 18, fontWeight: "bold", lineLimit: 1, minimumScaleFactor: 0.6, color: { light: "#0f172a", dark: "#f1f5f9" } },
            { type: "text", content: "Followers", textStyle: "caption2", color: { light: "#64748b", dark: "#94a3b8" }, lineLimit: 1, minimumScaleFactor: 0.7 },
          ]},
          { type: "vstack", spacing: 0, alignment: "center", flex: 1, children: [
            { type: "text", content: "523", fontSize: 18, fontWeight: "bold", lineLimit: 1, minimumScaleFactor: 0.6, color: { light: "#0f172a", dark: "#f1f5f9" } },
            { type: "text", content: "Following", textStyle: "caption2", color: { light: "#64748b", dark: "#94a3b8" }, lineLimit: 1, minimumScaleFactor: 0.7 },
          ]},
        ]},
      ],
    },

    medium: {
      type: "hstack", padding: 14, spacing: 16, cornerRadius: 16,
      background: { light: "#F8F9FA", dark: "#1C1C1E" },
      children: [
        { type: "vstack", spacing: 6, alignment: "center", children: [
          initialsAvatar(52, 19),
          { type: "text", content: "Alex Kim", textStyle: "headline", color: { light: "#0f172a", dark: "#f1f5f9" } },
          { type: "text", content: "@alexkim", textStyle: "caption", color: { light: "#64748b", dark: "#94a3b8" } },
          active(seen, 10),
        ]},
        { type: "divider", color: { light: "#e5e7eb", dark: "#3f3f46" } },
        { type: "vstack", spacing: 8, alignment: "leading", flex: 1, children: [
          { type: "hstack", spacing: 4, children: [
            { type: "vstack", spacing: 0, alignment: "center", flex: 1, children: [
              { type: "text", content: "142", fontSize: 20, fontWeight: "bold", lineLimit: 1, minimumScaleFactor: 0.6, color: { light: "#0f172a", dark: "#f1f5f9" } },
              { type: "text", content: "Posts", textStyle: "caption2", color: { light: "#64748b", dark: "#94a3b8" }, lineLimit: 1, minimumScaleFactor: 0.7 },
            ]},
            { type: "vstack", spacing: 0, alignment: "center", flex: 1, children: [
              { type: "text", content: "8.2K", fontSize: 20, fontWeight: "bold", lineLimit: 1, minimumScaleFactor: 0.6, color: { light: "#0f172a", dark: "#f1f5f9" } },
              { type: "text", content: "Followers", textStyle: "caption2", color: { light: "#64748b", dark: "#94a3b8" }, lineLimit: 1, minimumScaleFactor: 0.7 },
            ]},
            { type: "vstack", spacing: 0, alignment: "center", flex: 1, children: [
              { type: "text", content: "523", fontSize: 20, fontWeight: "bold", lineLimit: 1, minimumScaleFactor: 0.6, color: { light: "#0f172a", dark: "#f1f5f9" } },
              { type: "text", content: "Following", textStyle: "caption2", color: { light: "#64748b", dark: "#94a3b8" }, lineLimit: 1, minimumScaleFactor: 0.7 },
            ]},
          ]},
          { type: "text", content: "Full-stack developer \u00B7 Open source contributor", textStyle: "caption", color: { light: "#64748b", dark: "#94a3b8" }, lineLimit: 1,
            padding: { top: 6, bottom: 6, leading: 12, trailing: 12 },
            background: { light: "#EEEEF0", dark: "#2C2C2E" }, cornerRadius: 8, clipShape: "capsule" },
          { type: "hstack", spacing: 6, children: [
            ...follow(12),
            { type: "button", label: "View Stats", action: "view_stats",
              backgroundColor: { light: "#667eea", dark: "#764ba2" }, color: "#ffffff", fontSize: 12, cornerRadius: 8 },
          ]},
        ]},
      ],
    },

    large: {
      type: "vstack", padding: 14, spacing: 6, cornerRadius: 16,
      background: { light: "#F8F9FA", dark: "#1C1C1E" },
      children: [
        // The buttons column has a fixed width: stretched, it took half the row and the name
        // column wrapped every line (Notification Centre, 344 pt: the bottom row was cut off).
        { type: "hstack", spacing: 12, children: [
          initialsAvatar(60, 22),
          { type: "vstack", spacing: 4, alignment: "leading", flex: 1, children: [
            { type: "text", content: "Alex Kim", textStyle: "title2", fontWeight: "bold", color: { light: "#0f172a", dark: "#f1f5f9" } },
            { type: "text", content: "@alexkim \u00B7 Developer", textStyle: "footnote", color: { light: "#64748b", dark: "#94a3b8" }, lineLimit: 1 },
            active(seen, 11),
            { type: "text", content: "Full-stack developer. Open source contributor. Coffee enthusiast.", textStyle: "footnote", color: { light: "#64748b", dark: "#94a3b8" }, lineLimit: 2 },
          ]},
          { type: "vstack", spacing: 6, frame: { width: 92 }, children: [
            ...follow(12),
            { type: "button", label: "Edit", action: "edit_profile",
              backgroundColor: { light: "#667eea", dark: "#764ba2" }, color: "#ffffff", fontSize: 12, cornerRadius: 8 },
          ]},
        ]},
        { type: "divider", color: { light: "#e5e7eb", dark: "#3f3f46" } },
        { type: "hstack", spacing: 8, children: [
          { type: "vstack", spacing: 2, alignment: "center", padding: 8, flex: 1,
            background: { light: "#EEF2FF", dark: "#27272A" }, cornerRadius: 12, children: [
            { type: "text", content: "142", fontSize: 22, fontWeight: "bold", lineLimit: 1, minimumScaleFactor: 0.6, color: { light: "#667eea", dark: "#818CF8" } },
            { type: "text", content: "Posts", textStyle: "caption", color: { light: "#64748b", dark: "#94a3b8" } },
          ]},
          { type: "vstack", spacing: 2, alignment: "center", padding: 8, flex: 1,
            background: { light: "#F0FDF4", dark: "#27272A" }, cornerRadius: 12, children: [
            { type: "text", content: "8.2K", fontSize: 22, fontWeight: "bold", lineLimit: 1, minimumScaleFactor: 0.6, color: { light: "#22C55E", dark: "#4ADE80" } },
            { type: "text", content: "Followers", textStyle: "caption", color: { light: "#64748b", dark: "#94a3b8" } },
          ]},
          { type: "vstack", spacing: 2, alignment: "center", padding: 8, flex: 1,
            background: { light: "#FFF7ED", dark: "#27272A" }, cornerRadius: 12, children: [
            { type: "text", content: "523", fontSize: 22, fontWeight: "bold", lineLimit: 1, minimumScaleFactor: 0.6, color: { light: "#F59E0B", dark: "#FBBF24" } },
            { type: "text", content: "Following", textStyle: "caption", color: { light: "#64748b", dark: "#94a3b8" } },
          ]},
        ]},
        { type: "divider", color: { light: "#e5e7eb", dark: "#3f3f46" } },
        { type: "text", content: "Activity (7 days)", textStyle: "footnote", fontWeight: "semibold", color: { light: "#64748b", dark: "#94a3b8" } },
        { type: "chart", chartType: "area", tint: { light: "#667eea", dark: "#818CF8" }, chartData: [
          { label: "Mon", value: 5 }, { label: "Tue", value: 12 }, { label: "Wed", value: 8 },
          { label: "Thu", value: 15 }, { label: "Fri", value: 22 }, { label: "Sat", value: 7 },
          { label: "Sun", value: 11 },
        ]},
        { type: "hstack", spacing: 8, children: [
          { type: "label", text: "3 new followers today", systemName: "person.badge.plus", iconColor: { light: "#22C55E", dark: "#4ADE80" }, fontSize: 12, color: { light: "#64748b", dark: "#94a3b8" } },
          { type: "spacer" },
          { type: "label", text: "Streak: 14 days", systemName: "flame.fill", iconColor: "#F59E0B", fontSize: 12, color: { light: "#64748b", dark: "#94a3b8" } },
        ]},
      ],
    },
  };
}

export const userProfile: PresetDef = {
  icon: "\u{1F464}",
  name: "User Profile",
  onAction(action, _payload, log) {
    switch (action) {
      case "edit_profile": log("Opening profile editor..."); break;
      case "view_stats": log("Viewing detailed stats..."); break;
    }
  },
  config: buildProfile(),
  builder: buildProfile,
};
