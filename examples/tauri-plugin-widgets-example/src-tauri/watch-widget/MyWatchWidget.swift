import WidgetKit
import SwiftUI
import TauriWidgets

// ─── Apple Watch widget entry point ──────────────────────────────────────────
// `npx tauri-widgets init-ios --watch` adds the WatchWidgetExtension target for this folder
// to src-tauri/gen/apple/project.yml, so this file is yours: edit it freely, init-ios never
// overwrites it (unless --force).
//
// widgetId must match the JS side: setWidgetConfig(config) uses "default". The iPhone mirrors
// that config and its data to the watch (plugins.widgets.watch: true); nothing is set here.

@main
struct WatchWidgets: WidgetBundle {
    var body: some Widget {
        MyWatchWidget()
    }
}

struct MyWatchWidget: Widget {
    let kind = "MyTauriWidget"
    let appGroup = "group.com.s00d.tauriwidgets.example"
    let widgetId = "example"

    var body: some WidgetConfiguration {
        StaticConfiguration(
            kind: kind,
            provider: TauriWidgetProvider(appGroup: appGroup, widgetId: widgetId, kind: kind)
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
