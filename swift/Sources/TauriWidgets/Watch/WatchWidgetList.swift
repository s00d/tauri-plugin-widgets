#if os(watchOS)
import SwiftUI
import WidgetKit

/// The watch app's screen: every mirrored widget (`TauriWatchMirror.widgetIds`) drawn by
/// `TauriWidgetView` with its accessory (rectangular) layout, as the watch widget draws it.
/// Redrawn when the store changes (`TauriWatchMirror.storeChanged`: a mirror arrived or a tap
/// was queued). Taps run the widget's own intents, which on watchOS queue them for the iPhone
/// (`TauriWidgetDataStore.forwardTap`) like a tap on the watch widget.
public struct TauriWatchWidgetList: View {
    public let appGroup: String
    @State private var entries: [TauriWidgetEntry] = []

    /// `appGroup`: the Info.plist `TauriWidgetsAppGroup` (what `init-ios --watch` writes).
    public init(appGroup: String = Bundle.main.object(forInfoDictionaryKey: "TauriWidgetsAppGroup") as? String ?? "") {
        self.appGroup = appGroup
    }

    public var body: some View {
        Group {
            if entries.isEmpty {
                Text("Waiting for the iPhone app")
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.secondary)
            } else {
                ScrollView {
                    VStack(spacing: 8) {
                        ForEach(entries, id: \.widgetId) { entry in
                            TauriWidgetView(entry: entry)
                                .environment(\.tauriInApp, true)
                                .frame(maxWidth: .infinity, minHeight: 64)
                                .padding(8)
                                .background(.quaternary, in: RoundedRectangle(cornerRadius: 12))
                        }
                    }
                }
            }
        }
        .onAppear(perform: load)
        .onReceive(NotificationCenter.default.publisher(for: TauriWatchMirror.storeChanged)) { _ in load() }
    }

    // ponytail: one entry per change (the timeline's first); time-driven content (`timer`,
    // scheduled entries) redraws on the next store change, not on its own. Add a TimelineView
    // over `TauriTimeline.entries` if the app screen must tick.
    private func load() {
        entries = TauriWatchMirror.widgetIds(appGroup: appGroup).compactMap {
            TauriTimeline.current(appGroup: appGroup, widgetId: $0, family: .accessoryRectangular)
        }
    }
}
#endif
