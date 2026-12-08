import ActivityKit
import SwiftUI
import TauriWidgets

/// What the plugin's `startActivity` / `updateActivity` / `endActivity` do on iOS, without
/// Tauri: an `Activity<TauriActivityAttributes>` whose state is the activity request JSON.
@main
struct HostApp: App {
    var body: some Scene {
        WindowGroup { ContentView() }
    }
}

enum Step {
    /// The Lock Screen layout the UI test looks for.
    static func json(_ text: String) -> String {
        #"{"title":"UITest","layout":{"type":"vstack","children":[{"type":"text","content":"\#(text)"}]}}"#
    }
}

struct ContentView: View {
    @State private var status = "idle"

    var body: some View {
        VStack(spacing: 24) {
            Button("Start") { Task { await start() } }.accessibilityIdentifier("start")
            Button("Update") { Task { await update() } }.accessibilityIdentifier("update")
            Button("End") { Task { await end() } }.accessibilityIdentifier("end")
            Text(status).accessibilityIdentifier("status")
        }
        .padding()
    }

    private var current: Activity<TauriActivityAttributes>? {
        Activity<TauriActivityAttributes>.activities.first
    }

    @MainActor private func start() async {
        for a in Activity<TauriActivityAttributes>.activities { await a.end(nil, dismissalPolicy: .immediate) }
        do {
            _ = try Activity.request(
                attributes: TauriActivityAttributes(id: "uitest", group: ""),
                content: .init(state: .init(json: Step.json("TW step one")), staleDate: nil)
            )
            status = "started"
        } catch {
            status = "error: \(error.localizedDescription)"
        }
    }

    @MainActor private func update() async {
        guard let a = current else { status = "error: no activity"; return }
        await a.update(.init(state: .init(json: Step.json("TW step two")), staleDate: nil))
        status = "updated"
    }

    @MainActor private func end() async {
        guard let a = current else { status = "error: no activity"; return }
        await a.end(nil, dismissalPolicy: .immediate)
        status = "ended"
    }
}
