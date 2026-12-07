#if os(watchOS)
import SwiftUI
import WidgetKit

/// The watch app's screen: every mirrored placement of every App Group
/// (`TauriWatchMirror.placements`: each widget and each of its instances) drawn by
/// `TauriWidgetView` with its accessory (rectangular) layout, as the watch widget draws it.
/// Redrawn when the store changes (`TauriWatchMirror.storeChanged`: a mirror arrived or a tap
/// was queued). Taps run the widget's own intents, which on watchOS queue them for the iPhone
/// (`TauriWidgetDataStore.forwardTap`) like a tap on the watch widget.
public struct TauriWatchWidgetList: View {
    public let appGroups: [String]
    @State private var entries: [(key: String, entry: TauriWidgetEntry)] = []

    /// `appGroups`: the Info.plist App Groups (what `init-ios --watch` writes).
    public init(appGroups: [String] = TauriWatchMirror.infoGroups()) {
        self.appGroups = appGroups
    }

    public init(appGroup: String) {
        self.init(appGroups: [appGroup])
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
                        ForEach(entries, id: \.key) { row in
                            TauriWidgetView(entry: row.entry)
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
        entries = TauriWatchMirror.placements(appGroups: appGroups).compactMap { p in
            TauriTimeline.current(appGroup: p.group, widgetId: p.widgetId, instance: p.instance, family: .accessoryRectangular)
                .map { (key: p.key, entry: $0) }
        }
    }
}
#endif
