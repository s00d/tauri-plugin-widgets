package git.s00d.widgets

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Log
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.drawable.IconCompat
import git.s00d.widgets.QuickActionField as Q
import org.json.JSONArray
import org.json.JSONObject

/**
 * Quick actions as app shortcuts (ADR 0010 C3). The system's `ShortcutManager` owns the list:
 * each shortcut's launch intent carries its `QuickAction` JSON, so nothing is copied.
 */
object Shortcuts {
    const val EXTRA_ID = "tauri_widgets_shortcut"
    const val EXTRA_ITEM = "tauri_widgets_item"
    private const val META_SEEDED = "quick_actions_seeded"
    private const val TAG = "TauriShortcuts"

    private fun info(context: Context, launch: Intent, item: JSONObject, rank: Int): ShortcutInfoCompat {
        val id = item.getString(Q.ID)
        val title = item.optString(Q.TITLE)
        val intent = Intent(launch).putExtra(EXTRA_ID, id).putExtra(EXTRA_ITEM, item.toString())
        val b = ShortcutInfoCompat.Builder(context, id)
            .setShortLabel(title)
            .setLongLabel(item.opt(Q.SUBTITLE) as? String ?: title)
            .setIntent(intent)
            .setRank(rank)
        (item.opt(Q.SYSTEM_NAME) as? String)?.takeIf { it.isNotBlank() }
            ?.let { drawSystemIconBitmap(context, it, 48, 0xFF424242.toInt()) }
            ?.let { b.setIcon(IconCompat.createWithBitmap(it)) }
        return b.build()
    }

    /**
     * Replace the dynamic shortcuts with [items]; past the launcher's cap (its maximum minus the
     * app's manifest shortcuts) only the first ones, with a warning. False when the app has no
     * launcher activity or updates are rate-limited.
     */
    fun publish(context: Context, items: JSONArray): Boolean {
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: return false
        val cap = (ShortcutManagerCompat.getMaxShortcutCountPerActivity(context) -
            ShortcutManagerCompat.getShortcuts(context, ShortcutManagerCompat.FLAG_MATCH_MANIFEST).size).coerceAtLeast(0)
        if (items.length() > cap) Log.w(TAG, "${items.length()} quick actions, this launcher takes $cap: the first $cap are published")
        val list = (0 until minOf(items.length(), cap)).map { info(context, launch, items.getJSONObject(it), it) }
        return ShortcutManagerCompat.setDynamicShortcuts(context, list)
    }

    /** The dynamic shortcuts as `QuickAction`s, in rank order. */
    fun list(context: Context): JSONArray = JSONArray().also { out ->
        ShortcutManagerCompat.getDynamicShortcuts(context).sortedBy { it.rank }
            .mapNotNull { Resolve.json(it.intent.getStringExtra(EXTRA_ITEM)) as? JSONObject }
            .forEach { out.put(it) }
    }

    /** Ask the launcher to pin the dynamic shortcut [id]; false when there is none or the launcher cannot pin. */
    fun pin(context: Context, id: String): Boolean {
        if (!ShortcutManagerCompat.isRequestPinShortcutSupported(context)) return false
        val s = ShortcutManagerCompat.getDynamicShortcuts(context).firstOrNull { it.id == id } ?: return false
        return ShortcutManagerCompat.requestPinShortcut(context, s, null)
    }

    /** Publish the manifest's static [items] once (the app's later lists win); true when published. */
    fun seed(context: Context, items: JSONArray): Boolean {
        val meta = WidgetStoreKeys.metaPrefs(context)
        if (items.length() == 0 || meta.getBoolean(META_SEEDED, false)) return false
        meta.edit().putBoolean(META_SEEDED, true).commit()
        if (ShortcutManagerCompat.getDynamicShortcuts(context).isNotEmpty()) return false
        return publish(context, items)
    }

    /**
     * A launch from a shortcut: its `url` opens, else the action is queued for [group]
     * (`widgetId: "shortcut"`) and a live plugin is woken. The extras are removed, so the same
     * intent (a recreated activity) is not delivered twice. False when [intent] is no shortcut launch.
     * Only the id is read from [intent] (the launcher activity is exported, so any app can forge
     * the extras): the item comes from the published (dynamic or pinned) shortcut, an unknown id is ignored.
     */
    fun deliver(context: Context, intent: Intent?, group: String): Boolean {
        val id = intent?.getStringExtra(EXTRA_ID) ?: return false
        intent.removeExtra(EXTRA_ID)
        intent.removeExtra(EXTRA_ITEM)
        val flags = ShortcutManagerCompat.FLAG_MATCH_DYNAMIC or ShortcutManagerCompat.FLAG_MATCH_PINNED
        val item = ShortcutManagerCompat.getShortcuts(context, flags).firstOrNull { it.id == id }
            ?.let { Resolve.json(it.intent.getStringExtra(EXTRA_ITEM)) as? JSONObject }
            ?: return false.also { Log.w(TAG, "unknown shortcut $id ignored") }
        val url = (item.opt(Q.URL) as? String)?.takeIf { it.isNotBlank() }
        if (url != null) {
            runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
                .onFailure { Log.w(TAG, "no app opens $url") }
            return true
        }
        WidgetStoreKeys.enqueueAction(context, group, id, jsonText(item.opt(Q.PAYLOAD)), "shortcut")
        Log.i(TAG, "deliver shortcut:$id group=$group")
        WidgetBridgePlugin.pluginInstance?.takeIf { it.isAlive() }?.notifyPendingActions(group)
        return true
    }
}
