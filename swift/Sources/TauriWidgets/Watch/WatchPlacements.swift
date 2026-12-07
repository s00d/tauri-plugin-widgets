import AppIntents
import Foundation
import SwiftUI
import WidgetKit

/// One widget placement of one App Group the watch mirrors: the widget id and its instance
/// (nil: the default). The Wear `Placement` (ADR 0014 §5.1), same key.
public struct TauriWatchPlacement: Hashable, Sendable {
    public let group: String
    public let widgetId: String
    public let instance: String?

    public init(group: String, widgetId: String, instance: String?) {
        self.group = group
        self.widgetId = widgetId
        self.instance = instance?.isEmpty == true ? nil : instance
    }

    /// `group|widgetId#instance` (`group|widgetId` for the default).
    public var key: String { group + Self.separator + scopedId }
    public var scopedId: String { TauriWidgetStoreKeys.scopedId(widgetId, instance) }

    static let separator = "|"

    /// The placement of a `key`; nil when malformed.
    public init?(key: String) {
        guard let bar = key.firstIndex(of: "|"), bar != key.startIndex else { return nil }
        let scoped = key[key.index(after: bar)...]
        let parts = scoped.split(separator: Character(TauriWidgetStoreKeys.instanceSeparator), maxSplits: 1,
                                 omittingEmptySubsequences: false)
        guard let w = parts.first, !w.isEmpty else { return nil }
        self.init(group: String(key[..<bar]), widgetId: String(w), instance: parts.count > 1 ? String(parts[1]) : nil)
    }
}

extension TauriWatchMirror {
    /// Every placement of the mirrored stores, as Wear's `Placements.all` lists them
    /// (`tests/fixtures/watch/placements.json`): groups sorted; per group widgets sorted by id,
    /// each with its default (when it has `config:<id>`) first, then its `instances:<id>`
    /// entries in list order, then any other `config:<id>#<inst>` sorted; no `activity.` ids;
    /// each once.
    public static func placements(maps: [String: [String: String]]) -> [TauriWatchPlacement] {
        let prefix = TauriWidgetStoreKeys.configPrefix
        return maps.keys.sorted().flatMap { g -> [TauriWatchPlacement] in
            let map = maps[g] ?? [:]
            let configs = map.keys.filter { $0.hasPrefix(prefix) }.compactMap { key -> (String, String?)? in
                guard let p = TauriWatchPlacement(key: g + TauriWatchPlacement.separator + key.dropFirst(prefix.count)),
                      !p.widgetId.hasPrefix("activity.") else { return nil }
                return (p.widgetId, p.instance)
            }
            return Set(configs.map(\.0)).sorted().flatMap { w -> [TauriWatchPlacement] in
                var order: [String?] = configs.contains { $0.0 == w && $0.1 == nil } ? [nil] : []
                let named = instanceIds(map, widgetId: w) + configs.filter { $0.0 == w }.compactMap(\.1).sorted()
                for inst in named where !order.contains(inst) { order.append(inst) }
                return order.map { TauriWatchPlacement(group: g, widgetId: w, instance: $0) }
            }
        }
    }

    /// The placements of the groups' stores (`placements(maps:)`).
    public static func placements(appGroups: [String]) -> [TauriWatchPlacement] {
        placements(maps: Dictionary(appGroups.map { ($0, TauriWidgetDataStore.loadFreshestMap(appGroup: $0)) }) { a, _ in a })
    }

    /// The ids of `instances:<widgetId>` in list order.
    static func instanceIds(_ map: [String: String], widgetId: String) -> [String] {
        instanceItems(map, widgetId: widgetId).compactMap { $0["id"] as? String }.filter { !$0.isEmpty }
    }

    private static func instanceItems(_ map: [String: String], widgetId: String) -> [[String: Any]] {
        guard let raw = map.text(TauriWidgetStoreKeys.instancesPrefix + widgetId),
              let list = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [Any] else { return [] }
        return list.compactMap { $0 as? [String: Any] }
    }

    /// The instance's `title` from `instances:<id>`, else `widgetId` (`widgetId · instance` for
    /// an instance without one).
    public static func title(_ p: TauriWatchPlacement, maps: [String: [String: String]]) -> String {
        guard let instance = p.instance else { return p.widgetId }
        let item = instanceItems(maps[p.group] ?? [:], widgetId: p.widgetId).first { $0["id"] as? String == instance }
        if let t = item?["title"] as? String, !t.isEmpty { return t }
        return "\(p.widgetId) · \(instance)"
    }

    /// The placement a widget's intent chose (`key`), only in a group the watch carries; no
    /// choice yet (a new widget) is the default placement of `preferred` (the template's
    /// widgetId), else the first. A chosen placement the store no longer lists stays chosen
    /// (it draws "No configuration" until the app sets it again).
    public static func resolve(key: String?, groups: [String], placements: [TauriWatchPlacement],
                               preferred: String? = nil) -> TauriWatchPlacement? {
        guard let key else {
            return placements.first { $0.widgetId == preferred && $0.instance == nil } ?? placements.first
        }
        guard let p = TauriWatchPlacement(key: key), groups.contains(p.group) else { return nil }
        return p
    }
}

/// One choice of the watch widget's configuration: a placement the iPhone mirrored.
public struct TauriWatchPlacementEntity: AppEntity, Hashable {
    public let id: String
    public let title: String

    public init(id: String, title: String) {
        self.id = id
        self.title = title
    }

    public static var typeDisplayRepresentation: TypeDisplayRepresentation = "Widget"
    public var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(title)") }
    public static var defaultQuery = TauriWatchPlacementQuery()
}

/// Every placement of the watch's App Groups (Info.plist `TauriWidgetsAppGroups`).
public struct TauriWatchPlacementQuery: EntityQuery {
    public init() {}

    public static func all(groups: [String] = TauriWatchMirror.infoGroups()) -> [TauriWatchPlacementEntity] {
        let maps = Dictionary(groups.map { ($0, TauriWidgetDataStore.loadFreshestMap(appGroup: $0)) }) { a, _ in a }
        return TauriWatchMirror.placements(maps: maps).map {
            TauriWatchPlacementEntity(id: $0.key, title: TauriWatchMirror.title($0, maps: maps))
        }
    }

    public func entities(for identifiers: [String]) async throws -> [TauriWatchPlacementEntity] {
        let known = Self.all()
        return identifiers.map { id in known.first { $0.id == id } ?? TauriWatchPlacementEntity(id: id, title: id) }
    }

    public func suggestedEntities() async throws -> [TauriWatchPlacementEntity] { Self.all() }

    public func defaultResult() async -> TauriWatchPlacementEntity? { Self.all().first }
}

/// Configuration intent of the watch widget: which mirrored placement it shows.
public struct TauriWatchPlacementIntent: WidgetConfigurationIntent {
    public static var title: LocalizedStringResource = "Choose"
    public static var description = IntentDescription("Pick which widget this shows.")

    @Parameter(title: "Widget")
    public var placement: TauriWatchPlacementEntity?

    public init() {}

    public init(placement: TauriWatchPlacementEntity?) {
        self.placement = placement
    }
}

#if os(watchOS) // `recommendations()` configures watch widgets; iOS uses TauriInstanceProvider
/// Timeline provider of `AppIntentConfiguration(kind:intent: TauriWatchPlacementIntent.self, …)`:
/// every mirrored placement of every App Group the watch carries, one recommendation each (the
/// watch face and Smart Stack offer them to pick).
public struct TauriWatchPlacementProvider: AppIntentTimelineProvider {
    public typealias Entry = TauriWidgetEntry
    public typealias Intent = TauriWatchPlacementIntent

    public let appGroups: [String]
    /// The widget id a new widget shows before one is picked (`resolve`).
    public let preferred: String?
    public let refreshMinutes: Int

    public init(appGroups: [String] = TauriWatchMirror.infoGroups(), preferred: String? = nil, refreshMinutes: Int = 15) {
        self.appGroups = appGroups
        self.preferred = preferred
        self.refreshMinutes = max(1, refreshMinutes)
    }

    public func recommendations() -> [AppIntentRecommendation<TauriWatchPlacementIntent>] {
        TauriWatchPlacementQuery.all(groups: appGroups).map {
            AppIntentRecommendation(intent: TauriWatchPlacementIntent(placement: $0), description: $0.title)
        }
    }

    private func placement(_ intent: TauriWatchPlacementIntent) -> TauriWatchPlacement? {
        TauriWatchMirror.resolve(key: intent.placement?.id, groups: appGroups,
                                 placements: TauriWatchMirror.placements(appGroups: appGroups), preferred: preferred)
    }

    public func placeholder(in context: Context) -> TauriWidgetEntry {
        TauriWidgetEntry(date: Date(), config: nil, family: context.family, appGroup: appGroups.first ?? "", widgetId: "default")
    }

    public func snapshot(for configuration: TauriWatchPlacementIntent, in context: Context) async -> TauriWidgetEntry {
        guard let p = placement(configuration) else { return placeholder(in: context) }
        if context.isPreview {
            return TauriTimeline.preview(appGroup: p.group, widgetId: p.widgetId, instance: p.instance,
                                         family: context.family) ?? placeholder(in: context)
        }
        return await timeline(p, context, trigger: "snapshot").entries.first ?? placeholder(in: context)
    }

    public func timeline(for configuration: TauriWatchPlacementIntent, in context: Context) async -> Timeline<TauriWidgetEntry> {
        guard let p = placement(configuration) else {
            return Timeline(entries: [placeholder(in: context)], policy: .never)
        }
        return await timeline(p, context, trigger: "timeline")
    }

    private func timeline(_ p: TauriWatchPlacement, _ context: Context, trigger: String) async -> Timeline<TauriWidgetEntry> {
        await withCheckedContinuation { cont in
            TauriTimeline.timeline(
                appGroup: p.group, widgetId: p.widgetId, instance: p.instance, family: context.family,
                refreshMinutes: refreshMinutes, trigger: trigger
            ) { cont.resume(returning: $0) }
        }
    }
}
#endif
