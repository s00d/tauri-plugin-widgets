import SwiftUI

// MARK: - Color helpers

extension Color {
    public init(hex: String) {
        var h = hex.trimmingCharacters(in: CharacterSet(charactersIn: "#"))
        if h.count == 3 || h.count == 4 {
            h = h.map { "\($0)\($0)" }.joined()
        }
        var rgb: UInt64 = 0; Scanner(string: h).scanHexInt64(&rgb)
        let r, g, b, a: Double
        switch h.count {
        case 6:
            r = Double((rgb >> 16) & 0xFF) / 255
            g = Double((rgb >> 8) & 0xFF) / 255
            b = Double(rgb & 0xFF) / 255; a = 1
        case 8:
            r = Double((rgb >> 24) & 0xFF) / 255
            g = Double((rgb >> 16) & 0xFF) / 255
            b = Double((rgb >> 8) & 0xFF) / 255
            a = Double(rgb & 0xFF) / 255
        default:
            r = 0; g = 0; b = 0; a = 1
        }
        self.init(red: r, green: g, blue: b, opacity: a)
    }

    /// A color string by the shared grammar (`TauriColor.parse`); nil when invalid (the
    /// field is unset and the element's default applies).
    static func parsed(_ s: String) -> Color? {
        guard let p = TauriColor.parse(s) else { return nil }
        return p.hasPrefix("#") ? Color(hex: p) : semantic(p)
    }

    /// A light / dark pair; nil when either side is invalid (the whole pair is unset).
    static func adaptive(light: String, dark: String) -> Color? {
        guard let l = parsed(light), let d = parsed(dark) else { return nil }
        #if os(iOS)
        return Color(UIColor { traits in
            traits.userInterfaceStyle == .dark ? UIColor(d) : UIColor(l)
        })
        #elseif os(watchOS)
        return d // the watch is always dark
        #elseif canImport(AppKit)
        return Color(NSColor(name: nil) { appearance in
            appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? NSColor(d) : NSColor(l)
        })
        #else
        return l
        #endif
    }

    static func semantic(_ name: String) -> Color? {
        switch name {
        case "label": return .primary
        case "secondaryLabel": return .secondary
        case "accent": return .accentColor
        case "systemRed": return .red
        case "systemGreen": return .green
        case "systemBlue": return .blue
        case "systemOrange": return .orange
        case "systemYellow": return .yellow
        case "systemPurple": return .purple
        case "systemPink": return .pink
        case "systemGray": return .gray
        #if os(iOS)
        case "systemBackground": return Color(UIColor.systemBackground)
        case "secondarySystemBackground": return Color(UIColor.secondarySystemBackground)
        case "separator": return Color(UIColor.separator)
        case "tertiaryLabel": return Color(UIColor.tertiaryLabel)
        #elseif os(watchOS)
        case "systemBackground": return .black
        case "secondarySystemBackground": return Color(white: 0.11)
        case "separator": return .gray
        case "tertiaryLabel": return .secondary
        #elseif canImport(AppKit)
        case "systemBackground": return Color(NSColor.windowBackgroundColor)
        case "secondarySystemBackground": return Color(NSColor.controlBackgroundColor)
        case "separator": return Color(NSColor.separatorColor)
        case "tertiaryLabel": return Color(NSColor.tertiaryLabelColor)
        #endif
        default: return nil
        }
    }
}

func resolveColor(_ cv: ColorValue?) -> Color? {
    guard let cv = cv else { return nil }
    switch cv {
    case .solid(let s): return Color.parsed(s)
    case .adaptive(let l, let d): return Color.adaptive(light: l, dark: d)
    }
}

/// The one color grammar of `ColorValue` strings (ADR 0001; `tests/fixtures/decode/colors.json`,
/// same in Kotlin and the desktop): `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA` (alpha last), the
/// documented named colors, `transparent`. Canonical `#rrggbbaa` or the name; nil when invalid.
public enum TauriColor {
    static let semanticNames: Set<String> = [
        "label", "secondaryLabel", "tertiaryLabel", "systemBackground", "secondarySystemBackground",
        "accent", "separator", "systemRed", "systemGreen", "systemBlue", "systemOrange", "systemYellow",
        "systemPurple", "systemPink", "systemGray",
    ]

    public static func parse(_ s: String) -> String? {
        if semanticNames.contains(s) { return s }
        if s == "transparent" { return "#00000000" }
        guard s.hasPrefix("#") else { return nil }
        let h = s.dropFirst().lowercased()
        guard [3, 4, 6, 8].contains(h.count), h.allSatisfy({ $0.isASCII && $0.isHexDigit }) else { return nil }
        let full = h.count <= 4 ? h.map { "\($0)\($0)" }.joined() : h
        return "#" + (full.count == 6 ? full + "ff" : full)
    }
}
