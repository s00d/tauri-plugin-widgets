package git.s00d.widgets.wear

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.wear.ongoing.OngoingActivity
import androidx.wear.ongoing.Status
import androidx.wear.phone.interactions.notifications.BridgingConfig
import androidx.wear.phone.interactions.notifications.BridgingManager
import git.s00d.widgets.ActivityStyle
import git.s00d.widgets.Colors
import org.json.JSONObject

/**
 * The phone's live activities on the watch (ADR 0014 §5.6): one local ongoing notification
 * per mirrored activity (tag [TAG]), posted from each snapshot the mirror applies; an activity
 * that left the snapshot is cancelled. API 36+: the Live Update promotion and `ProgressStyle`
 * ([ActivityStyle]); below, a Wear `OngoingActivity`. The phone's own activity notifications
 * are excluded from bridging, so the watch shows each activity once.
 */
object WatchActivities {
    const val TAG = "tauri-wear-activity"
    const val CHANNEL_ID = "tauri_wear_activities"
    const val EXTRA_GROUP = "git.s00d.widgets.wear.activity.group"
    const val EXTRA_ID = "git.s00d.widgets.wear.activity.id"
    const val EXTRA_ACTION = "git.s00d.widgets.wear.activity.action"
    private const val MAX_ACTIONS = 3

    /** How the bridging exclusion is set (a recorder in tests: the real one binds a system service). */
    @Volatile var bridging: (Context, Set<String>) -> Unit = { c, tags ->
        BridgingManager.fromContext(c).setConfig(BridgingConfig.Builder(c, true).addExcludedTags(tags).build())
    }

    /** Excludes the phone's activity notifications from bridging (process start of the watch runtime). */
    fun excludeBridged(ctx: Context) {
        runCatching { bridging(ctx, setOf(ActivityStyle.PHONE_TAG)) }
            .onFailure { android.util.Log.w(PhoneMirror.TAG, "bridging config not set: ${it.message}") }
    }

    /** Stable notification id of an activity. */
    fun notificationId(id: String): Int = id.hashCode() and 0x3FFFFFFF

    /** Posts [snapshot] (`{id: {group, ts, content}}`) and cancels the activities that left it. */
    fun show(ctx: Context, snapshot: Map<String, JSONObject>) {
        val nm = ctx.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            nm.createNotificationChannel(NotificationChannel(CHANNEL_ID, "Live activities", NotificationManager.IMPORTANCE_LOW))
        }
        val wanted = snapshot.keys.associateBy(::notificationId)
        nm.activeNotifications.filter { it.tag == TAG && it.id !in wanted }.forEach { nm.cancel(TAG, it.id) }
        if (!nm.areNotificationsEnabled()) {
            android.util.Log.i(PhoneMirror.TAG, "activities not shown: notifications are off for the watch app")
            return
        }
        for ((id, e) in snapshot) {
            val content = e.optJSONObject("content") ?: continue
            val group = e.optString("group")
            val nid = notificationId(id)
            nm.notify(TAG, nid, build(ctx, id, group, content, nid))
        }
    }

    private fun argb(v: Any?): Int? = (v as? String)?.let { Colors.argb(it, true) }

    internal fun build(ctx: Context, id: String, group: String, content: JSONObject, nid: Int): Notification {
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        val title = content.optString("title")
        val open = PendingIntent.getActivity(ctx, nid, Intent().setClassName(ctx.packageName, WatchApp.WATCH_ACTIVITY)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), flags)
        val icon = ctx.applicationInfo.icon.takeIf { it != 0 } ?: android.R.drawable.ic_dialog_info
        val b = NotificationCompat.Builder(ctx, CHANNEL_ID)
            .setSmallIcon(icon).setContentTitle(title).setOngoing(true).setOnlyAlertOnce(true).setSilent(true)
            .setCategory(NotificationCompat.CATEGORY_PROGRESS).setContentIntent(open)
        content.optString("body").takeIf { it.isNotEmpty() }?.let { b.setContentText(it) }
        content.optString("subText").takeIf { it.isNotEmpty() }?.let { b.setSubText(it) }
        argb(content.opt("tint"))?.let { b.setColor(it) }
        if (content.has("progress") && !content.isNull("progress")) {
            b.setProgress(1000, (content.optDouble("progress", 0.0).coerceIn(0.0, 1.0) * 1000).toInt(), false)
        }
        if (content.has("endsAt") && !content.isNull("endsAt")) {
            b.setWhen(content.optLong("endsAt")).setShowWhen(true).setUsesChronometer(true).setChronometerCountDown(true)
        } else if (content.has("startedAt") && !content.isNull("startedAt")) {
            b.setWhen(content.optLong("startedAt")).setShowWhen(true).setUsesChronometer(true)
        }
        val actions = content.optJSONArray("actions")
        for (i in 0 until minOf(actions?.length() ?: 0, MAX_ACTIONS)) {
            val a = actions!!.optJSONObject(i) ?: continue
            val url = a.optString("url").takeIf { it.isNotEmpty() && it != "null" }
            val pi = if (url != null) {
                PendingIntent.getActivity(ctx, nid * 4 + i, Intent().setClassName(ctx.packageName, WatchApp.WATCH_ACTIVITY)
                    .putExtra(ProtoLayoutRender.LINK_EXTRA, url).setData(Uri.parse("tauri-wear://link/$nid/$i"))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), flags)
            } else {
                PendingIntent.getBroadcast(ctx, nid * 4 + i, Intent(ctx, TauriWearActivityReceiver::class.java)
                    .putExtra(EXTRA_GROUP, group).putExtra(EXTRA_ID, id).putExtra(EXTRA_ACTION, a.optString("id")), flags)
            }
            b.addAction(0, a.optString("label"), pi)
        }
        b.extras.putBoolean("android.requestPromotedOngoing", true)
        if (Build.VERSION.SDK_INT >= 36) {
            val n = b.build()
            ActivityStyle.promoted(ctx, n, content, ::argb)?.let { return it }
            return n
        }
        OngoingActivity.Builder(ctx, nid, b).setStaticIcon(icon).setTouchIntent(open)
            .setStatus(Status.Builder().addTemplate(title.ifEmpty { " " }).build())
            .build().apply(ctx)
        return b.build()
    }
}

/** An action button of a mirrored activity: queued for the phone app as `activity.<id>`. */
class TauriWearActivityReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val group = intent.getStringExtra(WatchActivities.EXTRA_GROUP) ?: return
        val id = intent.getStringExtra(WatchActivities.EXTRA_ID) ?: return
        val action = intent.getStringExtra(WatchActivities.EXTRA_ACTION)?.takeIf { it.isNotEmpty() } ?: return
        val sent = WatchRuntime.get(context)?.mirror?.activityTap(group, id, action) ?: return
        if (sent.isDone) return
        val pending = goAsync()
        kotlin.concurrent.thread(name = "tauri-wear-activity") {
            runCatching { sent.get(20, java.util.concurrent.TimeUnit.SECONDS) }
            pending.finish()
        }
    }
}
