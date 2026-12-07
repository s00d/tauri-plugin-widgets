import WidgetKit
import SwiftUI
import TauriWidgets

// ─── Apple Watch widget entry point ──────────────────────────────────────────
// `npx tauri-widgets init-ios --watch` adds the WatchWidgetExtension target for this folder
// to src-tauri/gen/apple/project.yml, so this file is yours: edit it freely, init-ios never
// overwrites it (unless --force).
//
// The iPhone mirrors every widget placement (widgetId, and each `setWidgetInstances` item) of
// every App Group the watch carries (plugins.widgets.watch: true); nothing is set here. Each
// placement is offered as a recommendation on the watch face and in the Smart Stack; a new
// widget shows `widgetId` below (the iPhone widget's id) until another one is picked.

@main
struct WatchWidgets: WidgetBundle {
    var body: some Widget {
        MyWatchWidget()
        // Controls of tauri-widgets.controls.json (`npx tauri-widgets controls` writes
        // TauriControls.generated.swift here), in the Control Center of watchOS 26+:
        // if #available(watchOS 26.0, *) { TauriControls().body }
    }
}

struct MyWatchWidget: Widget {
    let kind = "{{WIDGET_KIND}}"
    let widgetId = "{{WIDGET_ID}}"

    var body: some WidgetConfiguration {
        AppIntentConfiguration(
            kind: kind,
            intent: TauriWatchPlacementIntent.self,
            provider: TauriWatchPlacementProvider(preferred: widgetId)
        ) { entry in
            TauriWidgetView(entry: entry)
        }
        .configurationDisplayName("My Widget")
        .description("Powered by Tauri")
        // Every watch family draws the config's `accessory` layout (complications and the Smart
        // Stack): circular, rectangular, inline and, on the watch only, corner.
        // `env.accessoryKind` says which; `env.accessoryKind == "corner"` is the corner one.
        .supportedFamilies(TauriTimeline.accessoryFamilies)
        .contentMarginsDisabled()
    }
}
