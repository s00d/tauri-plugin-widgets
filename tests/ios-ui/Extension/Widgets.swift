import SwiftUI
import TauriWidgets
import WidgetKit

/// The extension an app gets from `init-ios`, reduced to the live activity.
@main
struct Widgets: WidgetBundle {
    var body: some Widget {
        TauriLiveActivity()
    }
}
