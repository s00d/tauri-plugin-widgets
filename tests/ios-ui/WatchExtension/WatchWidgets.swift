import SwiftUI
import TauriWidgets
import WidgetKit

/// The watch widget extension an app gets: the plugin's provider and view, offered in every
/// watch accessory family (circular, rectangular, inline, corner), and the CLI's generated
/// controls (watchOS 26+), as the `init-ios --watch` template's commented line adds them.
@main
struct WatchWidgets: WidgetBundle {
    var body: some Widget {
        WatchWidget()
        if #available(watchOS 26.0, *) { TauriControls().body }
    }
}

struct WatchWidget: Widget {
    let kind = "TauriWatchWidget"

    var body: some WidgetConfiguration {
        StaticConfiguration(
            kind: kind,
            provider: TauriWidgetProvider(appGroup: "group.git.s00d.widgets.uitest", widgetId: "default", kind: kind)
        ) { entry in
            TauriWidgetView(entry: entry)
        }
        .configurationDisplayName("Tauri widget")
        .supportedFamilies(TauriTimeline.accessoryFamilies)
    }
}
