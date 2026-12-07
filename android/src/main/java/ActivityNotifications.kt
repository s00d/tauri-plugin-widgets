package git.s00d.widgets

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.compose.ui.graphics.toArgb
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import org.json.JSONObject

/**
 * Live activities on Android: an ongoing notification (title, body, progress, countdown
 * chip, up to three actions). Android 16 promotes it to a Live Update when the user allows
 * it (`android.requestPromotedOngoing`). Taps on actions are queued like widget taps with
 * `widgetId = "activity.<id>"`.
 */
object ActivityNotifications {
    const val CHANNEL_ID = "tauri_widget_activities"
    /** Tag of every activity notification: the Wear OS watch app excludes it from bridging
     *  (it posts the mirrored activity itself, ADR 0014 §5.6). */
    const val NOTIFY_TAG = "tauri-activity"
    private const val PREFS = "__tauri_widget_activities__"
    private const val KEY_NEXT_ID = "__next_id__"
    /** Group of the last activity posted: a push that arrives on a cold start uses it. */
    private const val KEY_GROUP = "__group__"
    /** Notification ids used by this plugin start here (stays clear of small app ids). */
    private const val ID_BASE = 0x7A110000
    const val EXTRA_ID = "git.s00d.widgets.activity.id"
    const val EXTRA_ACTION = "git.s00d.widgets.activity.action"
    const val EXTRA_GROUP = "git.s00d.widgets.activity.group"
    /** Delete intent of an activity notification (the user swiped it away). */
    const val ACTION_DISMISSED = "git.s00d.widgets.ACTIVITY_DISMISSED"

    /**
     * Updates of one activity closer than this are coalesced (the latest shows at the end of the
     * window). Android drops a package's posts above about 5/s, and each re-post re-inflates an
     * expanded notification (it collapses), so a 70 ms update loop must not reach `notify`.
     */
    const val MIN_UPDATE_INTERVAL_MS = 1000L

    /** Largest request a compact state may inflate to (generated from Rust `MAX_INFLATED_BYTES`). */
    const val MAX_INFLATED_BYTES = WireLimits.MAX_INFLATED_BYTES

    /**
     * The request of a content state (ADR 0008 §7): a plain state parsed; the compact form —
     * exactly `{"z": base64 of raw deflate, "n": byte length}` — inflated first. Null when the
     * state is not a JSON object, `n` is over 64 KiB, or `z` does not inflate to exactly `n`
     * bytes of a JSON object.
     */
    fun decodeState(state: String): JSONObject? {
        val obj = runCatching { JSONObject(state) }.getOrNull() ?: return null
        if (obj.length() != 2 || !obj.has("z") || !obj.has("n")) return obj
        val n = (obj.opt("n") as? Number)?.toInt()?.takeIf { it in 0..MAX_INFLATED_BYTES } ?: return null
        val z = obj.opt("z") as? String ?: return null
        val deflated = runCatching { android.util.Base64.decode(z, android.util.Base64.DEFAULT) }.getOrNull() ?: return null
        val inflater = java.util.zip.Inflater(true)
        try {
            // `nowrap` wants one dummy byte after the stream (Inflater docs).
            inflater.setInput(deflated + 0.toByte())
            // One byte over `n`: an output that fills it is longer than `n`.
            val out = ByteArray(n + 1)
            var len = 0
            while (len < out.size && !inflater.finished()) {
                val got = runCatching { inflater.inflate(out, len, out.size - len) }.getOrNull() ?: return null
                if (got == 0) break
                len += got
            }
            if (len != n || !inflater.finished()) return null
            return runCatching { JSONObject(String(out, 0, n, Charsets.UTF_8)) }.getOrNull()
        } finally {
            inflater.end()
        }
    }

    private fun prefs(c: Context) = c.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** Stable notification id per activity id; stored, so ids never collide. */
    fun notificationId(c: Context, id: String): Int {
        val p = prefs(c)
        val existing = p.getInt("id:$id", -1)
        if (existing >= 0) return existing
        val next = p.getInt(KEY_NEXT_ID, 0)
        val nid = ID_BASE + next
        p.edit().putInt("id:$id", nid).putInt(KEY_NEXT_ID, (next + 1) % 0xFFFF).commit()
        return nid
    }

    fun canPost(c: Context): Boolean =
        Build.VERSION.SDK_INT < 33 ||
            c.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    private fun ensureChannel(c: Context) {
        if (Build.VERSION.SDK_INT < 26) return
        val nm = c.getSystemService(NotificationManager::class.java) ?: return
        if (nm.getNotificationChannel(CHANNEL_ID) != null) return
        val label = runCatching { c.applicationInfo.loadLabel(c.packageManager).toString() }.getOrDefault("Activities")
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_ID, label, NotificationManager.IMPORTANCE_DEFAULT).apply {
                setSound(null, null)
                enableVibration(false)
            }
        )
    }

    /**
     * Status-bar icon must be a monochrome drawable: the launcher icon (often adaptive)
     * renders as a white square and can crash on API 26. Apps ship `tauri_activity_icon`.
     */
    @android.annotation.SuppressLint("DiscouragedApi") // name lookup: the resource lives in the app, not here
    private fun smallIcon(c: Context): Int =
        c.resources.getIdentifier("tauri_activity_icon", "drawable", c.packageName)
            .takeIf { it != 0 } ?: android.R.drawable.stat_notify_more

    /**
     * Contract v3 §3: `template` names a layout stored under `activity-template:{name}`; its
     * strings are resolved with `data` (`{{data.x}}`, `when`, `repeat`, …) and fields set
     * directly on the content win. Read order: the store, then `activities[name]` of the
     * bundled default [bundled] (ADR 0008 §1); unknown template: the content as sent.
     */
    internal fun expandTemplate(c: Context, content: JSONObject, group: String): JSONObject =
        // The bundled asset is read only for content with a template (not on every update).
        if (content.opt("template") !is String) content else expandTemplate(c, content, group, BundledDefaults.bytes(c))

    internal fun expandTemplate(
        c: Context,
        content: JSONObject,
        group: String,
        bundled: ByteArray?,
    ): JSONObject {
        val name = content.opt("template") as? String ?: return content
        val prefs = c.getSharedPreferences(WidgetSanitizer.sanitizeGroup(group, c.packageName), Context.MODE_PRIVATE)
        val raw = prefs.getString(WidgetSanitizer.sanitizeKey(WidgetStoreKeys.ACTIVITY_TEMPLATE_PREFIX + name), null)
        val tpl = Resolve.json(raw) as? JSONObject
            ?: runCatching { JSONObject(String(bundled!!, Charsets.UTF_8)).getJSONObject("activities").getJSONObject(name) }.getOrNull()
            ?: return content
        val now = System.currentTimeMillis()
        val ctx = Resolve.Context(now, currentLocaleTag(c), data = content.opt("data"), env = env(content, now))
        val out = Resolve.resolveFields(tpl, ctx)
        content.keys().forEach { k ->
            val v = content.opt(k)
            // Like Rust `resolve_activity`: a blank `title` takes the template's.
            val blankTitle = k == "title" && (v as? String)?.isBlank() == true
            if (k != "template" && k != "data" && !blankTitle && v != JSONObject.NULL) out.put(k, v)
        }
        return out
    }

    /** Contract v4 `env` of a notification: past `staleAt` it is stale; one fixed family. */
    internal fun env(content: JSONObject, now: Long): JSONObject {
        val staleAt = (content.opt("staleAt") as? Number)?.toLong()
        return JSONObject().put("platform", "android").put("family", "medium")
            .put("isStale", staleAt != null && now >= staleAt)
    }

    /** Android 16: the user lets this app post promoted (Live Update) notifications. */
    fun canPostPromoted(c: Context): Boolean {
        if (Build.VERSION.SDK_INT < 36) return false
        val nm = c.getSystemService(NotificationManager::class.java) ?: return false
        return runCatching { nm.javaClass.getMethod("canPostPromotedNotifications").invoke(nm) as Boolean }.getOrDefault(false)
    }

    /** Settings page for Live Updates (API 36), else the app's notification settings. */
    fun promotionSettingsIntent(c: Context): Intent = when {
        Build.VERSION.SDK_INT >= 36 -> Intent("android.settings.APP_NOTIFICATION_PROMOTION_SETTINGS")
            .putExtra(android.provider.Settings.EXTRA_APP_PACKAGE, c.packageName)
        Build.VERSION.SDK_INT >= 26 -> Intent(android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS)
            .putExtra(android.provider.Settings.EXTRA_APP_PACKAGE, c.packageName)
        else -> Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${c.packageName}"))
    }

    /** Length of the ProgressStyle track segments are scaled to. */
    private const val TRACK = 1000

    /** ProgressStyle plan: segments (length, argb) and points (position, argb) on a 0…total track. */
    internal data class ProgressPlan(val progress: Int, val segments: List<Pair<Int, Int?>>, val points: List<Pair<Int, Int?>>)

    /** A wire color by the shared grammar ([parseColor]); invalid = unset. The notification
     *  shows it opaque (the framework drops the alpha). */
    internal fun argb(c: Context, value: Any?): Int? = (value as? String)?.let { parseColor(c, it)?.toArgb() }

    /**
     * `progress` (0…1) on one `tint` segment; optional `progressSegments: [{length, color}]`
     * and `progressPoints: [{at: 0…1, color}]` replace / mark the track. Null without progress.
     */
    internal fun progressPlan(c: Context, content: JSONObject): ProgressPlan? {
        val segs = content.optJSONArray("progressSegments")
        if ((!content.has("progress") || content.isNull("progress")) && segs == null) return null
        // Lengths are relative (any positive number): scaled to a 1000 track, ratios kept.
        val raw = (0 until (segs?.length() ?: 0)).mapNotNull { i ->
            val o = segs!!.optJSONObject(i) ?: return@mapNotNull null
            o.optDouble("length", 0.0).takeIf { it > 0 && it.isFinite() }?.let { it to argb(c, o.opt("color")) }
        }
        val sum = raw.sumOf { it.first }
        val segments = raw.map { (len, color) -> Math.round(len / sum * TRACK).toInt().coerceAtLeast(1) to color }
            .ifEmpty { listOf(TRACK to argb(c, content.opt("tint"))) }
        val total = segments.sumOf { it.first }
        val pts = content.optJSONArray("progressPoints")
        val points = (0 until (pts?.length() ?: 0)).mapNotNull { i ->
            val o = pts!!.optJSONObject(i) ?: return@mapNotNull null
            // `ProgressStyle.Point` needs a position above 0.
            (o.optDouble("at", 0.0).coerceIn(0.0, 1.0) * total).toInt().coerceIn(1, total) to argb(c, o.opt("color"))
        }
        val progress = (content.optDouble("progress", 0.0).coerceIn(0.0, 1.0) * total).toInt()
        return ProgressPlan(progress, segments, points)
    }

    /**
     * API 36 Live Update: rebuild the compat notification with the framework builder
     * (`setRequestPromotedOngoing`, `setShortCriticalText`, `ProgressStyle`). Reflection,
     * because the plugin compiles against an older SDK. Null when unavailable.
     */
    private fun promoted(c: Context, n: android.app.Notification, content: JSONObject): android.app.Notification? {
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
            progressPlan(c, content)?.let { plan ->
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

    /**
     * Out-of-order guard (as iOS): an update of a running activity whose `timestamp` is older
     * than the last applied one is dropped. A fresh start always applies.
     */
    internal fun shouldApply(active: Boolean, last: Long?, ts: Long?): Boolean =
        !active || ts == null || last == null || ts >= last

    /**
     * Post or replace the notification for this request. Throws when it cannot be shown, and
     * for an update (`start = false`) of an activity that is not running (ended, swiped away);
     * false when dropped as stale (`timestamp` older than the last applied one).
     * [coalesce]: updates within [MIN_UPDATE_INTERVAL_MS] show the latest at the window end (the
     * app's loop); a push is shown at once (its service may stop before a deferred show).
     */
    fun post(c: Context, request: JSONObject, group: String, start: Boolean = true, coalesce: Boolean = true): Boolean {
        val content = expandTemplate(c, request, group)
        val id = content.optString("id")
        require(id.isNotBlank()) { "activity id must not be empty" }
        // One look at the shown notifications (a binder call) per update.
        val wasActive = isActive(c, id)
        check(start || wasActive) { "activity \"$id\" is not running" }
        check(canPost(c)) {
            "POST_NOTIFICATIONS is not granted; ask for it first (requestActivityPermission())"
        }
        val ts = content.optLong("timestamp", -1L).takeIf { content.has("timestamp") && !content.isNull("timestamp") && it >= 0 }
        val last = prefs(c).getLong("ts:$id", -1L).takeIf { it >= 0 }
        if (!shouldApply(wasActive, last, ts)) {
            android.util.Log.i(TAG, "activity $id: stale update dropped (timestamp $ts < $last)")
            return false
        }
        val nid = notificationId(c, id)
        try {
            // Built only when shown: a coalesced update that a later one replaces costs no build
            // (12-35 ms on a slow phone: pending intents, icons; no bitmaps).
            notifyCoalesced(c, id, fresh = !wasActive || !coalesce) {
                val built = builder(c, content, group, id, nid).build()
                NotificationManagerCompat.from(c).notify(NOTIFY_TAG, nid, promoted(c, built, content) ?: built)
            }
        } catch (e: SecurityException) {
            // Revoked between [canPost] and here: same error as the check above.
            throw IllegalStateException("POST_NOTIFICATIONS is not granted", e)
        }
        postedHere.add(id)
        prefs(c).edit().putString("active:$id", group).putString(KEY_GROUP, group)
            .putString("content:$id", content.toString()).apply {
                // No timestamp: keep the last one (iOS does too); a fresh start forgets an old one.
                if (ts != null) putLong("ts:$id", ts) else if (!wasActive) remove("ts:$id")
            }.apply()
        return true
    }

    /** Last `notify` per activity (uptime ms) and the update waiting for its window. */
    private val lastNotifyAt = java.util.concurrent.ConcurrentHashMap<String, Long>()
    private val pendingShow = java.util.concurrent.ConcurrentHashMap<String, () -> Unit>()
    private val mainHandler by lazy { Handler(Looper.getMainLooper()) }

    /**
     * Show now when [fresh] (a start) or the last notify of [id] is a window old; else keep
     * [show] as the pending one (latest wins) and show it on the main looper when the window
     * ends, if the activity is still running.
     */
    private fun notifyCoalesced(c: Context, id: String, fresh: Boolean, show: () -> Unit) {
        val now = SystemClock.uptimeMillis()
        val dueAt = lastNotifyAt[id]?.plus(MIN_UPDATE_INTERVAL_MS)
        if (fresh || dueAt == null || now >= dueAt) {
            pendingShow.remove(id)
            show()
            lastNotifyAt[id] = now
            return
        }
        if (pendingShow.put(id, show) != null) return // the flush is already scheduled
        mainHandler.postAtTime({
            val latest = pendingShow.remove(id) ?: return@postAtTime
            if (!isActive(c, id)) return@postAtTime
            runCatching(latest).onFailure { android.util.Log.w(TAG, "activity $id: coalesced update not shown (${it.message})") }
            lastNotifyAt[id] = SystemClock.uptimeMillis()
        }, dueAt)
    }

    /** The ongoing notification for [content] (expanded), not posted. */
    private fun builder(c: Context, content: JSONObject, group: String, id: String, nid: Int): NotificationCompat.Builder {
        ensureChannel(c)
        val b = NotificationCompat.Builder(c, CHANNEL_ID)
            .setSmallIcon(smallIcon(c))
            .setContentTitle(content.optString("title"))
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setCategory(category(content.optString("category")))
            .setVisibility(visibility(content.optString("visibility")))
        content.optString("body").takeIf { it.isNotEmpty() }?.let { b.setContentText(it) }
        content.optString("subText").takeIf { it.isNotEmpty() }?.let { b.setSubText(it) }
        // Android 16 promoted chip text: the extra here (older SDKs / fallback); on API 36
        // [promoted] also calls `setShortCriticalText`.
        content.optString("shortCriticalText").takeIf { it.isNotEmpty() }?.let {
            b.extras.putString(EXTRA_SHORT_CRITICAL_TEXT, it)
        }
        argb(c, content.opt("tint"))?.let { b.setColor(it) }
        if (content.has("progress") && !content.isNull("progress")) {
            val p = (content.optDouble("progress", 0.0).coerceIn(0.0, 1.0) * 1000).toInt()
            b.setProgress(1000, p, false)
        }
        if (content.has("endsAt") && !content.isNull("endsAt")) {
            b.setWhen(content.optLong("endsAt")).setShowWhen(true).setUsesChronometer(true)
            b.setChronometerCountDown(true)
        } else if (content.has("startedAt") && !content.isNull("startedAt")) {
            // Stopwatch counting up from startedAt.
            b.setWhen(content.optLong("startedAt")).setShowWhen(true).setUsesChronometer(true)
        }
        b.setContentIntent(openApp(c, content.optString("url").takeIf { it.isNotEmpty() }, nid))
        // Swiped away: forget it, so an update cannot bring it back (request code after the 3 actions).
        b.setDeleteIntent(
            PendingIntent.getBroadcast(
                c, nid * 4 + 3,
                Intent(c, ActivityActionReceiver::class.java).setAction(ACTION_DISMISSED).putExtra(EXTRA_ID, id),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            ),
        )
        val actions = content.optJSONArray("actions")
        if (actions != null) {
            for (i in 0 until minOf(actions.length(), 3)) {
                val a = actions.optJSONObject(i) ?: continue
                val url = a.optString("url").takeIf { it.isNotEmpty() && it != "null" }
                // `url`: open the deep link instead of queuing a widget-action.
                val pi = if (url != null) {
                    openApp(c, url, nid * 4 + i)
                } else {
                    val intent = Intent(c, ActivityActionReceiver::class.java)
                        .putExtra(EXTRA_ID, id)
                        .putExtra(EXTRA_ACTION, a.optString("id"))
                        .putExtra(EXTRA_GROUP, group)
                    PendingIntent.getBroadcast(
                        c, nid * 4 + i, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                    )
                }
                val icon = a.optString("systemName").takeIf { it.isNotEmpty() && it != "null" }
                    ?.let { actionIcon(c, it) } ?: 0
                b.addAction(icon, a.optString("label"), pi)
            }
        }
        // Android 16 Live Updates: ask for promotion; the system decides with the user setting.
        b.extras.putBoolean("android.requestPromotedOngoing", true)
        val vis = content.optString("visibility")
        // Lock screen: `private` shows a redacted copy (app name, timer, progress; no text,
        // no actions); `secret` hides it (no public version needed).
        if (vis == "private") b.setPublicVersion(publicVersion(c, content))
        if (isSamsung() && Build.VERSION.SDK_INT < 36) {
            samsungExtras(c, content, appLabel(c), android.graphics.drawable.Icon.createWithResource(c, smallIcon(c)))
                ?.let { b.addExtras(it) }
        }
        return b
    }

    private fun appLabel(c: Context): String =
        runCatching { c.applicationInfo.loadLabel(c.packageManager).toString() }.getOrDefault("")

    /** Redacted lock-screen copy for `visibility: private`: app name, timer and progress only. */
    internal fun publicVersion(c: Context, content: JSONObject): android.app.Notification {
        val p = NotificationCompat.Builder(c, CHANNEL_ID)
            .setSmallIcon(smallIcon(c))
            .setContentTitle(appLabel(c))
            .setOngoing(true)
            .setSilent(true)
            .setCategory(category(content.optString("category")))
        argb(c, content.opt("tint"))?.let { p.setColor(it) }
        if (content.has("progress") && !content.isNull("progress")) {
            p.setProgress(1000, (content.optDouble("progress", 0.0).coerceIn(0.0, 1.0) * 1000).toInt(), false)
        }
        if (content.has("endsAt") && !content.isNull("endsAt")) {
            p.setWhen(content.optLong("endsAt")).setShowWhen(true).setUsesChronometer(true)
            p.setChronometerCountDown(true)
        } else if (content.has("startedAt") && !content.isNull("startedAt")) {
            p.setWhen(content.optLong("startedAt")).setShowWhen(true).setUsesChronometer(true)
        }
        return p.build()
    }

    internal fun isSamsung(): Boolean = Build.MANUFACTURER.equals("samsung", ignoreCase = true)

    /**
     * Samsung One UI 7 Live Notifications / Now Bar (`android.ongoingActivityNoti.*`, read
     * with the `com.samsung.android.support.ongoing_activity` manifest flag; Samsung shows
     * them only for allow-listed apps). Applied below Android 16 only: on One UI 8+ the
     * Now Bar takes AOSP Live Updates, and `style >= 1` would move the notification off that
     * path. `secret` gets none (the Now Bar is on the lock screen); `private` shows the app
     * name there. Null when there is nothing to show.
     */
    internal fun samsungExtras(c: Context, content: JSONObject, appLabel: String, chipIcon: android.graphics.drawable.Icon?): android.os.Bundle? {
        val vis = content.optString("visibility")
        val title = content.optString("title")
        if (vis == "secret" || title.isBlank()) return null
        val body = content.optString("body").takeIf { it.isNotEmpty() && it != "null" }
        val chip = content.optString("shortCriticalText").takeIf { it.isNotEmpty() && it != "null" } ?: title
        return android.os.Bundle().apply {
            putInt(SAMSUNG + "style", 1)
            putString(SAMSUNG + "primaryInfo", title)
            body?.let { putString(SAMSUNG + "secondaryInfo", it) }
            putString(SAMSUNG + "chipExpandedText", chip)
            chipIcon?.let { putParcelable(SAMSUNG + "chipIcon", it) }
            argb(c, content.opt("tint"))?.let {
                putInt(SAMSUNG + "chipBgColor", it)
                putInt(SAMSUNG + "progressSegments.progressColor", it)
            }
            if (content.has("progress") && !content.isNull("progress")) {
                putInt(SAMSUNG + "progress", (content.optDouble("progress", 0.0).coerceIn(0.0, 1.0) * 100).toInt())
                putInt(SAMSUNG + "progressMax", 100)
            }
            if ((content.optJSONArray("actions")?.length() ?: 0) > 0) {
                putInt(SAMSUNG + "actionType", 1)
                putInt(SAMSUNG + "actionPrimarySet", 0)
            }
            if (vis == "private") {
                putString(SAMSUNG + "nowbarPrimaryInfo", appLabel)
                putString(SAMSUNG + "nowbarSecondaryInfo", "")
            }
        }
    }

    internal const val SAMSUNG = "android.ongoingActivityNoti."

    const val EXTRA_SHORT_CRITICAL_TEXT = "android.shortCriticalText"

    private val CATEGORIES = setOf("progress", "navigation", "transport", "workout", "status", "alarm", "service", "event")

    /** IR categories are the framework's `Notification.CATEGORY_*` strings. */
    internal fun category(raw: String): String = raw.takeIf { it in CATEGORIES } ?: NotificationCompat.CATEGORY_PROGRESS

    internal fun visibility(raw: String): Int = when (raw) {
        "private" -> NotificationCompat.VISIBILITY_PRIVATE
        "secret" -> NotificationCompat.VISIBILITY_SECRET
        else -> NotificationCompat.VISIBILITY_PUBLIC
    }

    /** App / framework drawable named like the symbol, else a public framework media icon, else 0. */
    internal fun actionIcon(c: Context, systemName: String): Int =
        systemIconResId(c, systemName).takeIf { it != 0 } ?: when (systemName.removeSuffix(".fill")) {
            "play" -> android.R.drawable.ic_media_play
            "pause" -> android.R.drawable.ic_media_pause
            "forward" -> android.R.drawable.ic_media_ff
            "backward" -> android.R.drawable.ic_media_rew
            "xmark" -> android.R.drawable.ic_menu_close_clear_cancel
            else -> 0
        }

    private class Optional(val value: Intent?)
    private val launchIntents = java.util.concurrent.ConcurrentHashMap<String, Optional>()

    private fun openApp(c: Context, url: String?, requestCode: Int): PendingIntent? {
        // The package manager query (~5 ms per update on a slow phone) once per process.
        val launch = launchIntents.getOrPut(c.packageName) { Optional(c.packageManager.getLaunchIntentForPackage(c.packageName)) }
            .value?.let { Intent(it) }
            // No launcher activity: a deep link still opens through the app's VIEW filter.
            ?: url?.let { Intent(Intent.ACTION_VIEW).setPackage(c.packageName).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK) }
            ?: return null
        if (url != null) {
            launch.action = Intent.ACTION_VIEW
            launch.data = Uri.parse(url)
        }
        return PendingIntent.getActivity(c, requestCode, launch, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    }

    /**
     * Ids this process posted that the system may not list yet (`notify` is asynchronous).
     * Empty in a new process: after a reboot or force-stop only shown notifications count.
     */
    private val postedHere: MutableSet<String> = java.util.Collections.synchronizedSet(mutableSetOf())

    /** Tests: a new process (reboot, force-stop) that has posted nothing yet. */
    internal fun processRestarted() = postedHere.clear().also { lastNotifyAt.clear(); pendingShow.clear() }

    /**
     * Running: recorded, and shown or just posted by this process. A record whose notification
     * is gone (reboot, force-stop) is cleared, so an update cannot bring it back.
     */
    fun isActive(c: Context, id: String): Boolean {
        if (!prefs(c).contains("active:$id")) return false
        val shown = runCatching { c.getSystemService(NotificationManager::class.java)?.activeNotifications?.map { it.id } }.getOrNull()
        if (shown == null || id in postedHere || notificationId(c, id) in shown) return true
        forget(c, id)
        return false
    }

    /** Drop the running record (timestamp guard, last content) of an activity no longer shown. */
    internal fun forget(c: Context, id: String) {
        postedHere.remove(id)
        pendingShow.remove(id)
        lastNotifyAt.remove(id)
        prefs(c).edit().remove("active:$id").remove("ts:$id").remove("content:$id").apply()
    }

    /** Group the plugin last posted an activity with (persisted), null before the first. */
    fun lastGroup(c: Context): String? = prefs(c).getString(KEY_GROUP, null)?.takeIf { it.isNotBlank() }

    /** ActivityKit's `default` dismissal: an ended activity stays up to 4 hours. */
    private const val DEFAULT_DISMISS_MS = 4 * 3600 * 1000L

    /**
     * End [id]. With [dismissAfterMs] > 0, or [policy] `default` (4 h), the final content
     * ([final], else the last shown) stays as a dismissable notification the system removes
     * after that time (API 26+; on 24–25 it stays until swiped away); otherwise it goes at once.
     * Either way the activity is over: updates are refused. False when it is not running.
     */
    fun end(c: Context, id: String, final: JSONObject? = null, dismissAfterMs: Long? = null, policy: String? = null): Boolean {
        if (!isActive(c, id)) return false
        val nid = notificationId(c, id)
        val group = prefs(c).getString("active:$id", null).orEmpty()
        val last = prefs(c).getString("content:$id", null)?.let { runCatching { JSONObject(it) }.getOrNull() }
        forget(c, id)
        val keepMs = dismissAfterMs?.takeIf { it > 0 } ?: DEFAULT_DISMISS_MS.takeIf { policy == "default" }
        // The activity is over: its final notification has no action buttons to tap.
        val content = (final?.let { expandTemplate(c, it, group) } ?: last)
            ?.let { JSONObject(it.toString()).apply { remove("actions") } }
        if (keepMs != null && content != null && canPost(c)) {
            try {
                val n = builder(c, content, group, id, nid).setOngoing(false).setTimeoutAfter(keepMs).build()
                NotificationManagerCompat.from(c).notify(NOTIFY_TAG, nid, n)
                return true
            } catch (e: SecurityException) {
                android.util.Log.w(TAG, "activity $id: final content not shown (${e.message})")
            }
        }
        NotificationManagerCompat.from(c).cancel(NOTIFY_TAG, nid)
        // Posted untagged by a build before the tag.
        NotificationManagerCompat.from(c).cancel(nid)
        return true
    }

    /** Ids still running (the user may have dismissed some on Android 14+; a reboot drops all). */
    fun list(c: Context): List<String> =
        prefs(c).all.keys.filter { it.startsWith("active:") }.map { it.removePrefix("active:") }.filter { isActive(c, it) }.sorted()
}

/** Action button tap: queue it for the app (delivered as `widget-action`); a swipe-away: forget it. */
class ActivityActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getStringExtra(ActivityNotifications.EXTRA_ID) ?: return
        if (intent.action == ActivityNotifications.ACTION_DISMISSED) return ActivityNotifications.forget(context, id)
        val action = intent.getStringExtra(ActivityNotifications.EXTRA_ACTION) ?: return
        val group = intent.getStringExtra(ActivityNotifications.EXTRA_GROUP) ?: return
        WidgetStoreKeys.enqueueAction(context, WidgetSanitizer.sanitizeGroup(group, context.packageName), action, null, "activity.$id")
        WidgetBridgePlugin.pluginInstance?.takeIf { it.isAlive() }?.notifyPendingActions(group)
    }
}
