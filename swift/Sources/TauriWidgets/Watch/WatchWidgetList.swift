#if os(watchOS)
import SwiftUI
import WidgetKit

/// The watch app's screen: every mirrored placement of every App Group
/// (`TauriWatchMirror.placements`: each widget and each of its instances) drawn by
/// `TauriWidgetView` with its accessory (rectangular) layout, as the watch widget draws it.
/// Each row ticks through its scheduled entries (a `TimelineView` over the config's change
/// dates, the entry at each date; `timer` text counts by itself). Redrawn when the store changes (`TauriWatchMirror.storeChanged`: a mirror arrived or a tap
/// was queued). Taps run the widget's own intents, which on watchOS queue them for the iPhone
/// (`TauriWidgetDataStore.forwardTap`) like a tap on the watch widget.
public struct TauriWatchWidgetList: View {
    public let appGroups: [String]
    @State private var rows: [Row] = []

    /// A placement and the dates its drawing changes at (from when the store was read).
    struct Row {
        let placement: TauriWatchPlacement
        let changes: [Date]
    }

    /// `appGroups`: the Info.plist App Groups (what `init-ios --watch` writes).
    public init(appGroups: [String] = TauriWatchMirror.infoGroups()) {
        self.appGroups = appGroups
    }

    public init(appGroup: String) {
        self.init(appGroups: [appGroup])
    }

    public var body: some View {
        Group {
            if rows.isEmpty {
                Text("Waiting for the iPhone app")
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.secondary)
            } else {
                ScrollView {
                    VStack(spacing: 8) {
                        ForEach(rows, id: \.placement.key) { row in
                            TimelineView(.explicit([Date()] + row.changes)) { tick in
                                let p = row.placement
                                if let entry = TauriTimeline.current(appGroup: p.group, widgetId: p.widgetId, instance: p.instance,
                                                                     family: .accessoryRectangular, at: tick.date) {
                                    TauriWidgetView(entry: entry)
                                        .environment(\.tauriInApp, true)
                                }
                            }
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

    private func load() {
        let now = Date()
        rows = TauriWatchMirror.placements(appGroups: appGroups).compactMap { p in
            guard TauriTimeline.current(appGroup: p.group, widgetId: p.widgetId, instance: p.instance,
                                        family: .accessoryRectangular, at: now) != nil else { return nil }
            return Row(placement: p, changes: TauriTimeline.changes(appGroup: p.group, widgetId: p.widgetId,
                                                                   instance: p.instance, after: now))
        }
    }
}
#endif
