package git.s00d.widgets

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Log
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.glance.GlanceId
import androidx.glance.action.ActionParameters
import androidx.glance.appwidget.action.ActionCallback
import androidx.glance.appwidget.state.updateAppWidgetState
import org.json.JSONObject

private const val CONFIG_STATE_KEY_NAME = "__widget_config_state__"
private const val NONCE_STATE_KEY_NAME = "__widget_nonce_state__"
internal val CONFIG_STATE_KEY = stringPreferencesKey(CONFIG_STATE_KEY_NAME)
internal val NONCE_STATE_KEY = stringPreferencesKey(NONCE_STATE_KEY_NAME)

internal val ACTION_KEY = ActionParameters.Key<String>("action")
internal val PAYLOAD_KEY = ActionParameters.Key<String>("payload")
internal val URL_KEY = ActionParameters.Key<String>("url")
internal val SET_KEY = ActionParameters.Key<String>("set")
/** `"source"`: the tap fetches the placement's `source` again (ADR 0008 §5). */
internal val REFRESH_KEY = ActionParameters.Key<String>("refresh")

/**
 * [bundled]: the bundled default file; [redraw]: the Glance state bump + update after the tap
 * (it runs on DataStore / WorkManager threads, so tests pass a fake). Glance uses the no-arg
 * constructor.
 */
class WidgetActionCallback(
    private val bundled: (Context) -> ByteArray? = BundledDefaults::bytes,
    private val redraw: suspend (Context, GlanceId, stateChanged: Boolean) -> Unit = ::redrawAfterTap,
) : ActionCallback {
    override suspend fun onAction(
        context: Context,
        glanceId: GlanceId,
        parameters: ActionParameters,
    ) {
        val appWidgetId = appWidgetIdOf(context, glanceId)
        val group = WidgetStoreKeys.resolveGroup(context, appWidgetId)
        var action = parameters[ACTION_KEY]
        var payload = parameters[PAYLOAD_KEY]
        val url = parameters[URL_KEY]
        val set = parameters[SET_KEY]?.takeIf { it.isNotBlank() }?.let { Resolve.json(it) as? JSONObject }
        val normalizedUrl = url?.trim().orEmpty().let {
            if (it.equals("null", ignoreCase = true) || it.equals("undefined", ignoreCase = true)) "" else it
        }
        val logicalWidgetId = WidgetStoreKeys.resolveWidgetId(context, appWidgetId)

        // Contract v3 `set`: write the placement's state in-process first, then the action.
        // `{{state.…}}` kept in the tap fields fills from the state right before this tap.
        var stateChanged = false
        var queued = false
        if (set != null || action?.contains("{{") == true || payload?.contains("{{") == true) {
            val fields = JSONObject().put("set", set).put("action", action).put("payload", payload)
            val (filled, merged) = tap(context, appWidgetId, fields)
            // Null: queued behind an action the app has not taken (`$tap`); nothing else to send.
            queued = filled == null
            action = filled?.opt("action") as? String
            payload = filled?.opt("payload") as? String
            stateChanged = merged != null
        }
        // Then `refresh: "source"` (throttled to once a minute), before the action.
        if (parameters[REFRESH_KEY] == "source") {
            val p = Placement.read(context, appWidgetId, bundled(context))
            WidgetSource.refresh(context, p.group, p.widgetId, p.instance)
        }

        // Action-driven buttons are the primary flow in widgets.
        // Only attempt URL open when no action is provided.
        if (queued) {
            WidgetBridgePlugin.pluginInstance?.takeIf { it.isAlive() }?.notifyPendingActions(group)
        } else if (!action.isNullOrBlank()) {
            // Always queue (one delivery path, nothing lost). A running app is woken to drain
            // it now; otherwise the host drains on Ready/Resumed.
            // With the placement (the scope its `set` wrote): the app answers into it.
            WidgetStoreKeys.enqueueAction(context, group, action, payload, logicalWidgetId,
                WidgetStoreKeys.placementInstance(context, appWidgetId))
            WidgetBridgePlugin.pluginInstance?.takeIf { it.isAlive() }?.notifyPendingActions(group)
        } else if (normalizedUrl.isNotBlank()) {
            val uri = Uri.parse(normalizedUrl)
            val intent = Intent(Intent.ACTION_VIEW, uri).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            val canHandle = intent.resolveActivity(context.packageManager) != null
            if (canHandle) {
                runCatching { context.startActivity(intent) }
                    .onFailure { e -> Log.e(TAG, "action open url failed=${e.message} url=$normalizedUrl", e) }
            } else {
                Log.w(TAG, "action open url skipped: no handler url=$normalizedUrl")
            }
        }

        redraw(context, glanceId, stateChanged)
    }

    /** Fill [tap] from the placement's stored state and apply its `set` ([WidgetStoreKeys.tapLocked]). */
    private fun tap(context: Context, appWidgetId: Int, tap: JSONObject): Pair<JSONObject?, Any?> {
        // The config the widget draws (store, else the bundled default) gives the defaults.
        val p = Placement.read(context, appWidgetId, bundled(context))
        val prefs = context.getSharedPreferences(p.group, Context.MODE_PRIVATE)
        val defaults = (Resolve.json(p.configRaw) as? JSONObject)?.opt("state")
        val out = WidgetStoreKeys.tapLocked(prefs, p.group, p.widgetId, p.instance, defaults, tap)
        out.second?.let { merged ->
            WidgetBridgePlugin.pluginInstance?.takeIf { it.isAlive() }?.notifyStateChanged(p.widgetId, p.instance, merged)
        }
        return out
    }
}

/**
 * Bump every Tauri widget's Glance state nonce: a running session recomposes only on a
 * Glance state change (`update` alone keeps showing what it composed), and WidgetRoot
 * re-reads prefs and the source cache when it does.
 */
internal suspend fun bumpWidgetNonces(context: Context) {
    val glanceIds = runCatching {
        androidx.glance.appwidget.GlanceAppWidgetManager(context).getGlanceIds(TauriGlanceWidget::class.java)
    }.getOrElse { emptyList() }
    val nonce = System.currentTimeMillis().toString()
    var success = 0
    for (glanceId in glanceIds) {
        runCatching { updateAppWidgetState(context, glanceId) { it[NONCE_STATE_KEY] = nonce } }
            .onSuccess { success += 1 }
            .onFailure { e -> Log.e(TAG, "bumpNonce failed ${e.message}", e) }
    }
    Log.d(TAG, "bumpWidgetNonces success=$success ids=${glanceIds.size} nonce=$nonce")
}

private suspend fun redrawAfterTap(context: Context, glanceId: GlanceId, stateChanged: Boolean) {
    if (stateChanged) {
        // A running session recomposes only on a Glance state change; WidgetRoot re-reads prefs.
        runCatching {
            updateAppWidgetState(context, glanceId) { it[NONCE_STATE_KEY] = System.currentTimeMillis().toString() }
        }.onFailure { e -> Log.e(TAG, "state nonce bump failed=${e.message}", e) }
    }
    runCatching { TauriGlanceWidget().update(context, glanceId) }
        .onFailure { e -> Log.e(TAG, "action-triggered update failed=${e.message}", e) }
}
