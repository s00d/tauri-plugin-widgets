import SwiftUI

/// The watch app that carries `WatchExtension` onto the watch and hosts `WatchRenderTests`.
/// It links nothing of the plugin: the widget extension is the part under test.
@main
struct WatchHostApp: App {
    var body: some Scene {
        WindowGroup {
            Text("TauriWidgets watch host").accessibilityIdentifier("watch-host")
        }
    }
}
