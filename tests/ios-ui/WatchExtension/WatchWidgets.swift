import SwiftUI
import TauriWidgets
import WidgetKit

/// The watch widget extension an app gets: the plugin's provider and view, offered in every
/// watch accessory family (circular, rectangular, inline, corner).
@main
struct WatchWidgets: WidgetBundle {
    var body: some Widget {
        WatchWidget()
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
