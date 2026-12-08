package git.s00d.widgets

import android.content.Context
import org.json.JSONObject

// Layout pick and locale shared by the phone widget and the watch (ADR 0014, core).

/**
 * The layout drawn for [size] (`tests/fixtures/sizes/`). Glance has no extra-large sizes
 * ([TauriGlanceWidget.familyFor] never returns them): `extraLarge` / `extraLargePortrait` are
 * drawn only when the config has no other layout; their branches keep the shared contract
 * (fall back to `large`).
 */
fun layoutFor(config: JSONObject, size: String): JSONObject? {
    fun o(k: String) = config.optJSONObject(k)
    val xl = o("extraLarge")
    val xlp = o("extraLargePortrait")
    val large = o("large") ?: o("medium") ?: o("small")
    return when (size) {
        "extraLarge" -> xl ?: large ?: xlp
        "extraLargePortrait" -> xlp ?: large ?: xl
        "large" -> large ?: xl ?: xlp
        "medium" -> o("medium") ?: o("large") ?: o("small") ?: xl ?: xlp
        else -> o("small") ?: o("medium") ?: o("large") ?: xl ?: xlp
    }
}

/** Device locale as BCP-47 (`pt-BR`). */
fun currentLocaleTag(context: Context): String {
    val conf = context.resources.configuration
    val loc = conf.locales[0]
    return loc?.toLanguageTag() ?: ""
}
