import Foundation
import SwiftUI
import XCTest
@testable import TauriWidgets

/// Live Activity presentations rendered host-side with ImageRenderer against
/// `tests/golden/ios/activity.*.png` (same record / compare convention as `CorpusRender`;
/// one golden: `GOLDEN_RECORD=1 CASE=activity.banner.medium swift test --filter CorpusActivityRender`).
///
/// Proves: for a resolved presentation (`env.isStale` / `isFullscreen` / `family`) the banner
/// picks its slot (`small` vs `layout`), `when` gates follow `env`, and each Dynamic Island
/// region draws its slot or its fallback (icon, `progress` %, title).
/// Not proven here (needs a device): reading `ActivityViewContext` / `isActivityFullscreen` /
/// `activityFamily` into `env`, the system chrome (`activityBackgroundTint`, island shape,
/// `keylineTint`, StandBy scaling) — the canvases below are approximations on black.
final class CorpusActivityRender: XCTestCase {
    private static let group = "group.test.activity"

    /// Slots read `env`; no `endsAt`, so `compactTrailing` falls back to the progress % (a timer
    /// would draw the wall clock).
    private static let full = ##"""
    {"id":"order.42","title":"Order #42","icon":"bicycle","tint":"#34C759","progress":0.3,
     "layout":{"type":"vstack","spacing":6,"alignment":"leading","padding":12,"children":[
       {"type":"text","content":"Order #42 · {{env.family}}","fontSize":15,"fontWeight":"semibold","color":"#fff"},
       {"type":"text","content":"Updates paused","fontSize":13,"color":"#FF9F0A","when":{"path":"env.isStale"}},
       {"type":"text","content":"StandBy","fontSize":13,"color":"#0A84FF","when":{"path":"env.isFullscreen"}},
       {"type":"progress","value":0.3,"tint":"#34C759"}]},
     "small":{"type":"vstack","alignment":"leading","padding":8,"children":[
       {"type":"text","content":"#42","fontSize":15,"fontWeight":"bold","color":"#fff"},
       {"type":"text","content":"late","fontSize":12,"color":"#FF9F0A","when":{"path":"env.isStale"}}]},
     "islandLeading":{"type":"text","content":"#42","fontSize":15,"fontWeight":"bold","color":"#34C759"},
     "islandTrailing":{"type":"text","content":"5 min","fontSize":15,"color":"#fff"},
     "islandCenter":{"type":"text","content":"Driver en route","fontSize":13,"color":"#fff"},
     "minimal":{"type":"text","content":"42","fontSize":13,"fontWeight":"bold","color":"#34C759"}}
    """##

    /// Only the required keys: every island region takes its fallback.
    private static let bare = ##"{"id":"order.7","title":"Order #7","icon":"bag.fill","tint":"#FF9F0A","progress":0.75}"##

    private func content(_ json: String, stale: Bool = false, fullscreen: Bool = false, family: String = "medium") -> TauriActivityContent {
        TauriActivityContent(json: json, env: TauriActivityContent.env(isStale: stale, isFullscreen: fullscreen, family: family))
    }

    private func check(_ name: String, width: CGFloat?, height: CGFloat? = nil, _ view: some View) async throws {
        if let filter = ProcessInfo.processInfo.environment["CASE"], !name.hasPrefix(filter) { return }
        let image = try await MainActor.run { () throws -> CGImage in
            let framed = view
                .frame(width: width, height: height)
                .background(Color.black)
                .environment(\.colorScheme, .dark)
                .environment(\.locale, Locale(identifier: "en-US"))
                .environment(\.timeZone, TimeZone(identifier: "UTC")!)
                .environment(\.sizeCategory, .large)
            return try CorpusRender.render(framed)
        }
        try PixelCompare.checkIosGolden(image, name: name)
    }

    /// Given one request, when the Lock Screen banner draws fresh, stale, in StandBy and on the
    /// Watch (`small` family, fresh and stale), then each matches its golden: the stale / StandBy
    /// rows appear only then, `{{env.family}}` names the family, the Watch draws the `small` slot.
    func testLockScreenBanner() async throws {
        let banner = { (c: TauriActivityContent, family: String) in
            TauriActivityBanner(content: c, family: family, group: Self.group, id: "order.42")
        }
        // iPhone 6.1" Lock Screen banner width; Watch Smart Stack about half of it.
        try await check("activity.banner.medium", width: 361, banner(content(Self.full), "medium"))
        try await check("activity.banner.medium.stale", width: 361, banner(content(Self.full, stale: true), "medium"))
        try await check("activity.banner.medium.fullscreen", width: 361,
                        banner(content(Self.full, fullscreen: true), "medium"))
        try await check("activity.banner.small", width: 170, banner(content(Self.full, family: "small"), "small"))
        try await check("activity.banner.small.stale", width: 170,
                        banner(content(Self.full, stale: true, family: "small"), "small"))
    }

    /// Given a request with every island slot and a bare one, when each Dynamic Island region
    /// draws, then the slots render as set and the bare request falls back: compact leading and
    /// minimal to the tinted `icon`, compact trailing to the progress %, bottom to the title.
    func testDynamicIslandRegions() async throws {
        let (g, id) = (Self.group, "order.42")
        let c = content(Self.full)
        try await check("activity.island.leading", width: 80, TauriActivityIsland.leading(c, g, id))
        try await check("activity.island.trailing", width: 80, TauriActivityIsland.trailing(c, g, id))
        try await check("activity.island.center", width: 200, TauriActivityIsland.center(c, g, id))
        try await check("activity.island.bottom", width: 371, TauriActivityIsland.bottom(c, g, id))
        try await check("activity.island.minimal", width: 37, height: 37, TauriActivityIsland.minimal(c, g, id))

        let b = content(Self.bare)
        try await check("activity.island.bare.compactLeading", width: 37, height: 37, TauriActivityIsland.compactLeading(b, g, id))
        try await check("activity.island.bare.compactTrailing", width: 52, height: 37, TauriActivityIsland.compactTrailing(b, g, id))
        try await check("activity.island.bare.minimal", width: 37, height: 37, TauriActivityIsland.minimal(b, g, id))
        try await check("activity.island.bare.bottom", width: 371, TauriActivityIsland.bottom(b, g, id))
    }

    /// Given a compact leading circular gauge framed 18×18 (the example's Download demo), when it
    /// draws in that box, then its ring is inside the box (a fixed 56 pt ring left it empty).
    @MainActor
    func testCircularGaugeFitsItsFrame() throws {
        let json = ##"{"id":"dl","title":"Downloading","progress":0.5,"compactLeading":{"type":"gauge","value":0.5,"gaugeStyle":"circular","tint":"#ffffff","frame":{"width":18,"height":18}}}"##
        let view = TauriActivityIsland.compactLeading(content(json), Self.group, "dl")
            .frame(width: 18, height: 18).background(Color.black)
        let image = try CorpusRender.render(view)
        XCTAssertGreaterThan(PixelCompare.brightPixels(image), 20, "the ring draws outside its 18×18 frame")
    }

    /// Given a bare request, when the expanded leading / trailing / center regions render, then
    /// they draw nothing (no slot: the region stays empty, not a placeholder).
    @MainActor
    func testAbsentExpandedRegionsDrawNothing() {
        let (b, g, id) = (content(Self.bare), Self.group, "order.7")
        for (name, view) in [("leading", AnyView(TauriActivityIsland.leading(b, g, id))),
                             ("trailing", AnyView(TauriActivityIsland.trailing(b, g, id))),
                             ("center", AnyView(TauriActivityIsland.center(b, g, id)))] {
            let image = ImageRenderer(content: view).cgImage
            XCTAssertTrue(image == nil || image!.width * image!.height == 0, "\(name) drew \(image.map { "\($0.width)x\($0.height)" } ?? "")")
        }
    }
}
