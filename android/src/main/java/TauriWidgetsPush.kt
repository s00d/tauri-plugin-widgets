package git.s00d.widgets

import android.content.Context

/**
 * Live activities from your server (the `tauri-plugin-widgets-push` crate, FCM data message
 * `{tauriWidgets: "activity", event, content, group?}`). The plugin has no Firebase
 * dependency: forward the data from your own service.
 *
 * ```kotlin
 * class PushService : FirebaseMessagingService() {
 *     override fun onMessageReceived(message: RemoteMessage) {
 *         if (TauriWidgetsPush.handle(this, message.data)) return
 *         // your own messages
 *     }
 * }
 * ```
 */
object TauriWidgetsPush {
    const val KEY = "tauriWidgets"

    /**
     * Apply an activity push. False when the message is not ours; true when it was ours
     * (applied, or dropped: malformed, stale, update of an activity that is not running).
     */
    @JvmStatic
    fun handle(context: Context, data: Map<String, String>): Boolean {
        if (data[KEY] != "activity") return false
        val c = context.applicationContext ?: context
        // The `{"n","z"}` envelope (ADR 0015), or plain from an older server; a broken envelope is dropped.
        val content = data["content"]?.let(ActivityNotifications::decodeState)
        val id = content?.optString("id").orEmpty()
        if (content == null || id.isBlank()) {
            android.util.Log.w(TAG, "activity push without a content id dropped")
            return true
        }
        // No group in the message: the one this activity runs in, else (cold start) the group
        // of the last local activity, else the widget group.
        val group = data["group"]?.takeIf { it.isNotBlank() }
            ?: ActivityNotifications.groupOf(c, id)
            ?: ActivityNotifications.lastGroup(c)
            ?: WidgetStoreKeys.resolveGroup(c)
        runCatching {
            when (data["event"]) {
                "start" -> ActivityNotifications.post(c, content, group, coalesce = false)
                // An update after the end (or a dismissal) must not bring the activity back;
                // [ActivityNotifications.isActive] (cleared by end(), the delete intent, and a
                // reboot / force-stop that removed the notification) decides, as in `post`.
                "update" -> if (ActivityNotifications.isActive(c, id)) {
                    ActivityNotifications.post(c, content, group, start = false, coalesce = false)
                } else {
                    android.util.Log.i(TAG, "activity push: $id is not running, update dropped")
                }
                "end" -> ActivityNotifications.end(c, id)
                else -> android.util.Log.w(TAG, "activity push: unknown event ${data["event"]}")
            }
        }.onFailure { android.util.Log.w(TAG, "activity push $id failed: ${it.message}") }
        return true
    }
}
