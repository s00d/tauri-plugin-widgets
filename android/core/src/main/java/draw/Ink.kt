package git.s00d.widgets

import android.content.Context
import org.json.JSONObject

/**
 * How the drawing code reads colours (ADR 0014, design §0.3 revision 3). The phone resolves
 * them through its Glance providers (resource colours that follow the launcher's night mode and
 * the wallpaper accent); the watch through the fixed palette of [Colors] (the watch is dark).
 */
interface Ink {
    /** The surface the bitmap is drawn on is dark (adaptive pairs pick `dark`). */
    val dark: Boolean
    /** ARGB of a colour value (a string or `{light, dark}`); null when unset or invalid. */
    fun color(value: Any?): Int?
    /** As [color], plus a gradient (`colors` / `stops`) drawn as its first stop. */
    fun background(value: Any?): Int?
}

/** [Ink] over [Colors] only: no resources, no host. */
class FixedInk(override val dark: Boolean) : Ink {
    override fun color(value: Any?): Int? = when (value) {
        is String -> Colors.argb(value, dark)
        is JSONObject -> if (value.has("light") || value.has("dark")) adaptive(value) else null
        else -> null
    }

    override fun background(value: Any?): Int? {
        if (value is JSONObject && !value.has("light") && !value.has("dark") && (value.has("colors") || value.has("stops"))) {
            val first = value.optJSONArray("stops")?.optJSONObject(0)?.widgetString("color", "")
                ?: value.optJSONArray("colors")?.optString(0, "")
            return first?.takeIf { it.isNotEmpty() }?.let { Colors.argb(it, dark) }
        }
        return color(value)
    }

    /** An invalid side makes the whole pair unset, as on the phone, Apple and the desktop. */
    private fun adaptive(value: JSONObject): Int? {
        val light = value.widgetString("light", value.widgetString("dark", ""))
        val darkSide = value.widgetString("dark", light)
        val l = Colors.argb(light, false) ?: return null
        val d = Colors.argb(darkSide, true) ?: return null
        return if (dark) d else l
    }
}

/** 1 px … the screen's longer side: every bitmap size goes through here, and a JSON `1e308`
 *  (Int.MAX_VALUE px) made `Bitmap.createBitmap` throw "Dimensions … are too large". */
fun dpToPx(context: Context, dp: Float): Int {
    val m = context.resources.displayMetrics
    return (dp * m.density).toInt().coerceIn(1, maxOf(m.widthPixels, m.heightPixels, 1))
}
