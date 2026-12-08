package git.s00d.widgets

import android.content.Context
import android.os.Build
import org.json.JSONObject

/**
 * The Live Update parts of a live activity notification shared by the phone
 * (`ActivityNotifications`) and the Wear OS watch (`WatchActivities`, ADR 0014 §5.6): the
 * `ProgressStyle` plan and the API 36 promotion. Colours come through the caller's [argb]
 * (the phone follows the launcher theme, the watch is dark).
 */
object ActivityStyle {
    private const val TAG = "TauriWidgets"

    /** Tag of the phone's activity notifications: the watch app excludes it from bridging. */
    const val PHONE_TAG = "tauri-activity"

    /** Length of the ProgressStyle track segments are scaled to. */
    private const val TRACK = 1000

    /** ProgressStyle plan: segments (length, argb) and points (position, argb) on a 0…total track. */
    data class ProgressPlan(val progress: Int, val segments: List<Pair<Int, Int?>>, val points: List<Pair<Int, Int?>>)

    /**
     * `progress` (0…1) on one `tint` segment; optional `progressSegments: [{length, color}]`
     * and `progressPoints: [{at: 0…1, color}]` replace / mark the track. Null without progress.
     */
    fun progressPlan(content: JSONObject, argb: (Any?) -> Int?): ProgressPlan? {
        val segs = content.optJSONArray("progressSegments")
        if ((!content.has("progress") || content.isNull("progress")) && segs == null) return null
        // Lengths are relative (any positive number): scaled to a 1000 track, ratios kept.
        val raw = (0 until (segs?.length() ?: 0)).mapNotNull { i ->
            val o = segs!!.optJSONObject(i) ?: return@mapNotNull null
            o.optDouble("length", 0.0).takeIf { it > 0 && it.isFinite() }?.let { it to argb(o.opt("color")) }
        }
        val sum = raw.sumOf { it.first }
        val segments = raw.map { (len, color) -> Math.round(len / sum * TRACK).toInt().coerceAtLeast(1) to color }
            .ifEmpty { listOf(TRACK to argb(content.opt("tint"))) }
        val total = segments.sumOf { it.first }
        val pts = content.optJSONArray("progressPoints")
        val points = (0 until (pts?.length() ?: 0)).mapNotNull { i ->
            val o = pts!!.optJSONObject(i) ?: return@mapNotNull null
            // `ProgressStyle.Point` needs a position above 0.
            (o.optDouble("at", 0.0).coerceIn(0.0, 1.0) * total).toInt().coerceIn(1, total) to argb(o.opt("color"))
        }
        val progress = (content.optDouble("progress", 0.0).coerceIn(0.0, 1.0) * total).toInt()
        return ProgressPlan(progress, segments, points)
    }

    /**
     * API 36 Live Update: rebuild [n] with the framework builder (`setRequestPromotedOngoing`,
     * `setShortCriticalText`, `ProgressStyle`). Reflection, because the callers compile against
     * an older SDK. Null when unavailable.
     */
    fun promoted(c: Context, n: android.app.Notification, content: JSONObject, argb: (Any?) -> Int?): android.app.Notification? {
        if (Build.VERSION.SDK_INT < 36) return null
        return runCatching {
            val fb = android.app.Notification.Builder.recoverBuilder(c, n)
            val cls = android.app.Notification.Builder::class.java
            // Promotion and the chip text are 36.1 (absent on 36.0); ProgressStyle is 36.0.
            // Each is optional: a missing one must not drop the segments and tint.
            runCatching { cls.getMethod("setRequestPromotedOngoing", Boolean::class.javaPrimitiveType).invoke(fb, true) }
                .onFailure { android.util.Log.w(TAG, "promotion unavailable: ${it.message}") }
            content.optString("shortCriticalText").takeIf { it.isNotEmpty() }?.let {
                runCatching { cls.getMethod("setShortCriticalText", String::class.java).invoke(fb, it) }
            }
            progressPlan(content, argb)?.let { plan ->
                val style = Class.forName("android.app.Notification\$ProgressStyle")
                val seg = Class.forName("android.app.Notification\$ProgressStyle\$Segment")
                val pt = Class.forName("android.app.Notification\$ProgressStyle\$Point")
                val ps = style.getConstructor().newInstance()
                val segments = plan.segments.map { (len, color) ->
                    seg.getConstructor(Int::class.javaPrimitiveType).newInstance(len).also { s ->
                        color?.let { seg.getMethod("setColor", Int::class.javaPrimitiveType).invoke(s, it) }
                    }
                }
                val points = plan.points.map { (at, color) ->
                    pt.getConstructor(Int::class.javaPrimitiveType).newInstance(at).also { p ->
                        color?.let { pt.getMethod("setColor", Int::class.javaPrimitiveType).invoke(p, it) }
                    }
                }
                style.getMethod("setProgressSegments", List::class.java).invoke(ps, segments)
                if (points.isNotEmpty()) style.getMethod("setProgressPoints", List::class.java).invoke(ps, points)
                style.getMethod("setProgress", Int::class.javaPrimitiveType).invoke(ps, plan.progress)
                fb.setStyle(ps as android.app.Notification.Style)
            }
            fb.build()
        }.onFailure { android.util.Log.w(TAG, "live update promotion unavailable: ${it.message}") }.getOrNull()
    }
}
