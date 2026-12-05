import WidgetKit
import SwiftUI
import TauriWidgets

// Enable App Groups in BOTH targets with:
// group.com.s00d.tauriwidgets.example

// Same shape as templates/ios-widget/MyWidget.swift.
@main
struct Widgets: WidgetBundle {
    var body: some Widget {
        MyWidget()
        // Live activities from `startActivity()` (Lock Screen + Dynamic Island).
        TauriLiveActivity(appProcessTaps: true)
        // Controls from src-tauri/tauri-widgets.controls.json (TauriControls.generated.swift).
        if #available(iOS 18.0, *) { TauriControls().body }
    }
}

struct MyWidget: Widget {
    let kind = "ExampleWidget"
    let appGroup = "group.com.s00d.tauriwidgets.example"
    let widgetId = "example"

    var body: some WidgetConfiguration {
        StaticConfiguration(
            kind: kind,
            provider: TauriWidgetProvider(appGroup: appGroup, widgetId: widgetId, refreshMinutes: 15, kind: kind)
        ) { entry in
            // Action buttons (calculator `=`) run in the app process: JS hears them at once.
            TauriWidgetView(entry: entry, appProcessTaps: true)
        }
        .configurationDisplayName("Example Widget")
        .description("Powered by Tauri")
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge, .systemExtraLarge,
                            .accessoryCircular, .accessoryRectangular, .accessoryInline])
        .contentMarginsDisabled()
    }
}
