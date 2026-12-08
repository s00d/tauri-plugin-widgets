package git.s00d.widgets

import java.util.Locale

/** Semantic names of the color grammar (exact spelling). */
private val SEMANTIC_COLOR_NAMES = setOf(
    "label", "secondaryLabel", "tertiaryLabel", "systemBackground", "secondarySystemBackground",
    "accent", "separator", "systemRed", "systemGreen", "systemBlue", "systemOrange", "systemYellow",
    "systemPurple", "systemPink", "systemGray",
)
private val HEX_COLOR = Regex("#([0-9a-fA-F]{3,4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})")

/**
 * The one color grammar of `ColorValue` strings (ADR 0001; `tests/fixtures/decode/colors.json`,
 * same on Apple and the desktop): `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA` (alpha last), the
 * documented named colors, `transparent`. Canonical `#rrggbbaa` or the name; null when invalid (the
 * field is unset and the element's default applies).
 */
fun colorSpec(raw: String): String? {
    if (raw in SEMANTIC_COLOR_NAMES) return raw
    if (raw == "transparent") return "#00000000"
    val h = HEX_COLOR.matchEntire(raw)?.groupValues?.get(1)?.lowercase(Locale.US) ?: return null
    val full = if (h.length <= 4) h.map { "$it$it" }.joinToString("") else h
    return "#" + if (full.length == 6) full + "ff" else full
}

/** Colour values without a host: the grammar to ARGB, semantic names from the fixed palette
 *  (the same values the phone's Glance code uses when a surface is pinned). */
object Colors {
    /** ARGB of a `ColorValue` string; null when invalid. */
    fun argb(raw: String, dark: Boolean): Int? {
        val spec = colorSpec(raw) ?: return null
        if (!spec.startsWith("#")) return semantic(spec, dark)
        val v = spec.substring(1).toLong(16)
        val r = (v shr 24 and 0xFF).toInt()
        val g = (v shr 16 and 0xFF).toInt()
        val b = (v shr 8 and 0xFF).toInt()
        val a = (v and 0xFF).toInt()
        return (a shl 24) or (r shl 16) or (g shl 8) or b
    }

    /** The fixed light / dark palette of a semantic name; null for any other name. */
    fun semantic(name: String, dark: Boolean): Int? = when (name.lowercase(Locale.US)) {
        "label" -> if (dark) 0xFFF2F2F7 else 0xFF111111
        "secondarylabel" -> if (dark) 0xFFC7C7CC else 0xFF555555
        "separator" -> if (dark) 0xFF3A3A3C else 0xFFD1D1D6
        "systembackground" -> if (dark) 0xFF1C1C1E else 0xFFFFFFFF
        "secondarysystembackground" -> if (dark) 0xFF2C2C2E else 0xFFF2F2F7
        "accent" -> if (dark) 0xFF89B4FA else 0xFF2563EB
        "tertiarylabel" -> if (dark) 0xFF464649 else 0xFFC4C4C7
        "systemred" -> if (dark) 0xFFFF453A else 0xFFFF3B30
        "systemgreen" -> if (dark) 0xFF30D158 else 0xFF34C759
        "systemblue" -> if (dark) 0xFF0A84FF else 0xFF007AFF
        "systemorange" -> if (dark) 0xFFFF9F0A else 0xFFFF9500
        "systemyellow" -> if (dark) 0xFFFFD60A else 0xFFFFCC00
        "systempurple" -> if (dark) 0xFFBF5AF2 else 0xFFAF52DE
        "systempink" -> if (dark) 0xFFFF375F else 0xFFFF2D55
        "systemgray" -> 0xFF8E8E93
        else -> null
    }?.toInt()
}

/** Track color ≈ tint @ 25% alpha over transparent (matches desktop tintTrack). */
fun trackColorFromTint(tintArgb: Int, surfaceDark: Boolean): Int {
    val a = 0x40 // ~25%
    val r = android.graphics.Color.red(tintArgb)
    val g = android.graphics.Color.green(tintArgb)
    val b = android.graphics.Color.blue(tintArgb)
    if (a > 0) {
        // Composite onto dark/light surface for opaque bitmap pixels
        val sr = if (surfaceDark) 0x0d else 0xe5
        val sg = if (surfaceDark) 0x11 else 0xe7
        val sb = if (surfaceDark) 0x17 else 0xeb
        val af = a / 255f
        val cr = (r * af + sr * (1 - af)).toInt().coerceIn(0, 255)
        val cg = (g * af + sg * (1 - af)).toInt().coerceIn(0, 255)
        val cb = (b * af + sb * (1 - af)).toInt().coerceIn(0, 255)
        return android.graphics.Color.rgb(cr, cg, cb)
    }
    return android.graphics.Color.rgb(r, g, b)
}
