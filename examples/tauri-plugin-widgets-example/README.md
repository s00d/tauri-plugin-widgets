# Widget Plugin Example

A demo app for [tauri-plugin-widgets](https://github.com/s00d/tauri-plugin-widgets).

Showcases all 20 element types across 19 widget presets with a live JSON editor, desktop widget windows, and native widget support on iOS/macOS/Android.

## Quick Start (Desktop)

```bash
pnpm install
pnpm tauri dev
```

## Platform-specific Setup

See [GUIDE.md](../../GUIDE.md) in the repository root for detailed instructions on running the example on **macOS**, **iOS**, **Android**, **Windows**, and **Linux**.

> **macOS note:** widgets appear in the system widget gallery only after a full build/install flow.  
> Build the app and move the resulting `.app` to **`/Applications`** (or install from the generated DMG), then add the widget.

## Project Structure

```
src/              — React frontend (widget builder UI)
  presets/        — 19 widget config presets
  App.tsx         — Main UI: preset selector, JSON editor, controls
src-tauri/        — Rust backend
  src/lib.rs      — Plugin registration
  tauri.conf.json — Tauri config
```

## Presets

Every preset except Calculator and Tasks changes with the app **closed**, from demo data
and the plugin's own mechanisms (no network), and has something to tap in the widget
(`set`, no app). While the app runs, its updater rebuilds the presets that have a `builder`
on top of that. `tests/unit/corpus_example_presets.test.ts` checks both for every preset.

| Preset | Changes with the app closed | Tap in the widget (no app) | App `action` |
|--------|-----------------------------|----------------------------|--------------|
| Weather | Hourly timeline entries for a day: sky, temperature, humidity, wind, weekday forecast | Wind / high-low line | Refresh |
| Calendar | Midnight entry moves today's highlight | Month title: month ↔ this week | Add Event |
| Tasks | — | Check off tasks | Open App (`url`) |
| Fitness | Day bar fills 07:00→22:00, reset timer counts to midnight, midnight entry | Water bar / +1 glass | Sync |
| Music | Bar and elapsed timer run; the queue plays on as entries | Heart per track | Prev / Play / Next |
| Crypto | Entries every 15 min for 6 h: prices, 24 h change, chart | Coin name: BTC → ETH → SOL | Refresh |
| Quote | Quote of the hour (entries) | Next: browse, then back to hourly | — |
| Social | Hourly entries: counters grow | Like | Likes / Followers / Share |
| Battery | iPhone gauge charges (`startAt`/`endAt`), "Full in" timer | Low Power toggle | Refresh |
| System | Entries every 10 min: gauges, CPU chart, processes; uptime timer | CPU·RAM ⇄ Disk·Temp | Refresh |
| Revenue | Hourly entries: today's revenue climbs; month bar fills | Week ↔ month | Export |
| Countdown | Day / h:m:s timers, bar, day-change entries | Card: Summer ↔ New Year | — |
| Analog Clock | Minute entries move the hands, digital time timer | Second city: Tokyo → London → New York | — |
| Traffic Light | Phase entries, bar and countdown | Request crossing | — |
| Live Metrics | Entries every 3 min for 30 min (150 ms ticks while the app runs) | Mute alerts | — |
| Calculator | — | Keys | `=` |
| User Profile | "Active … ago" relative date | Follow | View Stats / Edit |
| Dark Mode Demo | Clock timer, midnight entry | Badge counter, Accent toggle | Demo Action |
| Upcoming Payments | Midnight entry: Today / Tomorrow roll over | Row / Pay: mark paid | — |

Per-platform gaps: the Windows Widgets Board shows state but does not handle `set` taps,
switches entries only while the app runs and pushes timers about once a minute; Android
switches entries with an inexact alarm (late in Doze) and has no transitions; WidgetKit
animates a `startAt`/`endAt` bar live only for spans up to 10 minutes (longer ones step at
each entry); the desktop `date` relative text is drawn at each render.

## New Features Demonstrated

### Adaptive Colors (Dark Mode)

All presets now use adaptive colors that auto-adjust to the system theme:

```typescript
// Semantic color name — adapts automatically
{ color: "label" }
{ color: "secondaryLabel" }
{ color: "systemBackground" }

// Explicit light/dark pair
{ color: { light: "#000000", dark: "#FFFFFF" } }

// Background also supports adaptive
{ background: { light: "#F8F9FA", dark: "#1C1C1E" } }
```

### Semantic Text Styles

Text elements can use `textStyle` for platform-aware sizing that respects Dynamic Type:

```typescript
{ type: "text", content: "Title", textStyle: "title3", color: "label" }
{ type: "text", content: "Body text", textStyle: "body", color: "label" }
{ type: "text", content: "Small note", textStyle: "caption", color: "secondaryLabel" }
```

Available styles: `largeTitle`, `title`, `title2`, `title3`, `headline`, `subheadline`, `body`, `callout`, `footnote`, `caption`, `caption2`

### Container Element

A single-child wrapper for cards, badges, and avatars:

```typescript
{
  type: "container",
  contentAlignment: "center",
  clipShape: "circle",
  background: { light: "#DBEAFE", dark: "#1E3A5F" },
  frame: { width: 48, height: 48 },
  children: [
    { type: "image", systemName: "person.fill", color: "#2563EB", size: 20 }
  ]
}
```

### Android-safe layout examples

The example presets were updated to avoid overly complex trees. Prefer these patterns:

```typescript
// Good: flat metric card
{
  type: "vstack",
  spacing: 2,
  padding: 8,
  background: { light: "#EDE9FE", dark: "#313244" },
  cornerRadius: 8,
  children: [
    { type: "text", content: "Revenue", textStyle: "caption2", color: "secondaryLabel" },
    { type: "text", content: "$12,450", fontSize: 18, fontWeight: "bold", color: "#a6e3a1" }
  ]
}

// Avoid: unnecessary wrapper depth
{
  type: "container",
  children: [{ type: "vstack", children: [{ type: "text", content: "..." }] }]
}
```

Additional notes:
- Keep branches relatively shallow (about 3-4 levels in most cases).
- In dense rows, prefer direct children + `flex`.
- Always set `progress.label` to avoid host-level `null` rendering text.

### Clip Shape

Content masking for any element:

```typescript
{ clipShape: "circle" }   // Circular avatars
{ clipShape: "capsule" }  // Pill-shaped badges
{ clipShape: "rectangle" } // Rounded rectangles (uses cornerRadius)
```

### Flex Layout

Proportional space distribution within stacks:

```typescript
{
  type: "hstack",
  children: [
    { type: "text", content: "1/4", flex: 1 },
    { type: "text", content: "1/2", flex: 2 },
    { type: "text", content: "1/4", flex: 1 }
  ]
}
```

## App Group

This example uses `group.com.s00d.tauriwidgets.example` as the App Group identifier. When setting up native widgets on iOS/macOS, ensure both the main app and widget extension use this same identifier.
