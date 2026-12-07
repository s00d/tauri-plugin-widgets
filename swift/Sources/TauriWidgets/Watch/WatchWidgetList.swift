#if os(watchOS)
import SwiftUI
import WidgetKit

/// The watch app's screen: every mirrored placement of every App Group
/// (`TauriWatchMirror.placements`: each widget and each of its instances) drawn by
/// `TauriWidgetView` with its accessory (rectangular) layout, as the watch widget draws it.
/// Each row ticks through its scheduled entries (a `TimelineView` over the config's change
/// dates, the entry at each date, resolved from the row read once: `TauriTimeline.AppRow`;
/// `timer` text counts by itself). Read again when the store changes (`TauriWatchMirror.storeChanged`: a mirror arrived or a tap
/// was queued). Taps run the widget's own intents, which on watchOS queue them for the iPhone
/// (`TauriWidgetDataStore.forwardTap`) like a tap on the watch widget.
public struct TauriWatchWidgetList: View {
    public let appGroups: [String]
    @State private var rows: [Row] = []

    /// A placement and what was read for it (its entries and the dates they change at).
    struct Row {
        let placement: TauriWatchPlacement
        let read: TauriTimeline.AppRow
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
                            TimelineView(.explicit([Date()] + row.read.changes)) { tick in
                                if let entry = row.read.entry(at: tick.date, family: .accessoryRectangular) {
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
            TauriTimeline.appRow(appGroup: p.group, widgetId: p.widgetId, instance: p.instance, now: now)
                .map { Row(placement: p, read: $0) }
        }
    }
}
#endif
