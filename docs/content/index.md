---
title: tauri-plugin-widgets
description: Native widgets for Android, iOS, macOS, Windows, and Linux from one declarative JSON config.
navigation: false
---

```ts [main.ts]
import { setWidgetConfig, createWidgetWindow } from "tauri-plugin-widgets-api";

await setWidgetConfig({
  small: {
    type: "vstack", padding: 12, background: "#1a1a2e",
    children: [
      { type: "text", content: "72°", fontSize: 36, fontWeight: "bold", color: "#fff" },
      { type: "progress", value: 0.7, tint: "#4CAF50" },
    ],
  },
}, { group: "group.com.example.myapp", widgetId: "weather" });

// Desktop: a frameless window with the built-in renderer.
await createWidgetWindow({ label: "weather", width: 170, height: 170, group: "group.com.example.myapp", widgetId: "weather", size: "small" });
```

## Apple Watch

`npx tauri-widgets init-ios --watch` adds a watch app and a watch widget (watchOS 10+) and
turns on `plugins.widgets.watch`. The iPhone app keeps writing the store as usual; the plugin
mirrors it to the watch over WatchConnectivity. Complications and Smart Stack widgets draw the
config's `accessory` layout (`circular`, `rectangular`, `inline`, `corner`), and the watch app
lists the mirrored widgets. A toggle tapped on the watch flips at once, travels back to the
iPhone and reaches `onWidgetAction` like an iPhone tap. See
[Apple Watch and CarPlay](/features/apple-watch-carplay), including what is not yet verified
on a real device.
