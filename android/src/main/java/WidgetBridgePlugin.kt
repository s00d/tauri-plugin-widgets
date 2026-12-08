package git.s00d.widgets

import android.app.Activity
import android.app.PendingIntent
import android.app.StatusBarManager
import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.graphics.drawable.Icon
import android.os.Build
import androidx.annotation.RequiresApi
import android.util.Log
import android.webkit.WebView
import app.tauri.annotation.Command
import android.Manifest
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import git.s00d.widgets.wear.WearHooks
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.state.updateAppWidgetState
import androidx.glance.appwidget.updateAll
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.net.URL
import java.security.MessageDigest

@InvokeArg
class SetItemsRequest {
    var key: String = ""
    var value: String = ""
    var group: String = ""
}

/** `setWidgetSecret` / `deleteWidgetSecret` (ADR 0008 §4); checked in Rust first. */
@InvokeArg
class SecretRequest {
    var group: String = ""
    var name: String = ""
    var value: String? = null
}

@InvokeArg
class GetItemsRequest {
    var key: String = ""
    var group: String = ""
}

@InvokeArg
class SetRegisterWidgetRequest {
    var widgets: Array<String> = arrayOf()
}

@InvokeArg
class ReloadTimelinesRequest {
    var ofKind: String = ""
}

@InvokeArg
class WidgetActionRequest {
    var action: String = ""
    var payload: String? = null
}

@InvokeArg
class SetWidgetConfigRequest {
    var config: String = ""
    var group: String = ""
    var widgetId: String = "default"
}

@InvokeArg
class GetWidgetConfigRequest {
    var group: String = ""
    var widgetId: String = "default"
}

@InvokeArg
class PollPendingRequest {
    var group: String = ""
    /** Open streams (`"action"`, `"state"`); none: every stream. */
    var streams: Array<String>? = null
}

@InvokeArg
class ReportReceiptRequest {
    var receiptJson: String = ""
}

@InvokeArg
class FetchImageRequest {
    var url: String = ""
    var maxBytes: Long = 0
}

@InvokeArg
class GroupOnlyRequest {
    var group: String = ""
}

/** `postNotification`: what activity notifications need on Android 13+. Tauri's built-in
 *  `checkPermissions` / `requestPermissions` serve it (the system prompt); below 33 there is no
 *  runtime permission and both answer `granted` (overridden below). */
@TauriPlugin(permissions = [Permission(strings = [Manifest.permission.POST_NOTIFICATIONS], alias = "postNotification")])
class WidgetBridgePlugin(private val activity: Activity) : Plugin(activity) {

    // Method annotations are not inherited: the override keeps both, or the prompt's answer
    // (`requestPermissions` calls back "checkPermissions") never resolves.
    @Command
    @PermissionCallback
    override fun checkPermissions(invoke: Invoke) {
        if (Build.VERSION.SDK_INT >= 33) super.checkPermissions(invoke)
        else invoke.resolve(JSObject().put("postNotification", "granted"))
    }

    @Command
    override fun requestPermissions(invoke: Invoke) {
        if (Build.VERSION.SDK_INT >= 33) super.requestPermissions(invoke)
        else invoke.resolve(JSObject().put("postNotification", "granted"))
    }

    companion object {
        /**
         * Downloads every url image of a config into the plugin's url cache ([cache]: url, ttl
         * → the local path, or null): `image` elements anywhere (each gets its `localPath`) and
         * the complication `icon` (cached only: its source fields stay as written). The Wear OS
         * mirror reads the cache for the watch's blobs, the icon's included.
         */
        internal fun cacheImagesInJson(root: JSONObject, cache: (url: String, ttlMs: Long) -> String?) {
            fun ttl(node: JSONObject) = when {
                node.has("cacheTtlMs") -> node.optLong("cacheTtlMs", DEFAULT_IMAGE_CACHE_TTL_MS).coerceAtLeast(0L)
                node.has("cacheTtlSec") -> node.optLong("cacheTtlSec", DEFAULT_IMAGE_CACHE_TTL_MS / 1000L)
                    .coerceIn(0L, Long.MAX_VALUE / 1000L) * 1000L
                else -> DEFAULT_IMAGE_CACHE_TTL_MS
            }
            fun walk(node: Any?) {
                when (node) {
                    is JSONObject -> {
                        if (node.optString("type", "") == "image") {
                            val url = node.optString("url", "")
                            if (url.isNotBlank()) cache(url, ttl(node))?.takeIf { it.isNotBlank() }?.let { node.put("localPath", it) }
                        }
                        node.keys().asSequence().toList().forEach { walk(node.opt(it)) }
                    }
                    is JSONArray -> for (i in 0 until node.length()) walk(node.opt(i))
                }
            }
            walk(root)
            root.optJSONObject("complication")?.optJSONObject("icon")?.let { icon ->
                val url = icon.optString("url", "")
                if (url.startsWith("http://") || url.startsWith("https://")) cache(url, ttl(icon))
            }
        }

        private const val DEFAULT_IMAGE_CACHE_TTL_MS = 15 * 60 * 1000L
        private const val CONFIG_STATE_KEY_NAME = "__widget_config_state__"
        private const val NONCE_STATE_KEY_NAME = "__widget_nonce_state__"
        private const val TAG = "WidgetBridgePlugin"
        private val CONFIG_STATE_KEY = stringPreferencesKey(CONFIG_STATE_KEY_NAME)
        private val NONCE_STATE_KEY = stringPreferencesKey(NONCE_STATE_KEY_NAME)


        @Volatile
        var pluginInstance: WidgetBridgePlugin? = null
            private set

        /** Plugin commands run on the UI thread: image downloads and DataStore writes go here.
         *  One thread keeps config writes in call order. */
        private val io = java.util.concurrent.Executors.newSingleThreadExecutor()
    }

    private fun getMetaPrefs(): SharedPreferences {
        return activity.applicationContext.getSharedPreferences(WidgetStoreKeys.META_PREFS, Context.MODE_PRIVATE)
    }

    private fun bumpMetaNonce(editor: SharedPreferences.Editor, prefs: SharedPreferences) {
        val next = (WidgetStoreKeys.read(prefs, WidgetStoreKeys.META_NONCE)?.toLongOrNull() ?: 0L) + 1L
        WidgetStoreKeys.put(editor, WidgetStoreKeys.META_NONCE, next.toString())
        WidgetStoreKeys.put(editor, WidgetStoreKeys.META_UPDATED_AT, System.currentTimeMillis().toString())
    }

    private fun cfgHash(text: String?): String {
        if (text.isNullOrEmpty()) return "null"
        return runCatching { sha256Hex(text).take(12) }.getOrDefault("hash_err")
    }

    private fun getPrefs(group: String): SharedPreferences {
        val safeGroup = WidgetSanitizer.sanitizeGroup(group, activity.applicationContext.packageName)
        return WidgetStoreKeys.prefs(activity.applicationContext, safeGroup)
    }

    private fun sha256Hex(value: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(value.toByteArray())
        return digest.joinToString("") { "%02x".format(it) }
    }

    private fun cacheImageFromUrl(url: String, ttlMs: Long): String? {
        val safeUrl = url.trim()
        val file = ImageStore.urlFile(activity.applicationContext, safeUrl) ?: return null
        file.parentFile?.mkdirs()
        val effectiveTtl = ttlMs.coerceAtLeast(0L)
        if (file.exists() && file.length() > 0) {
            if (effectiveTtl == 0L) return file.absolutePath
            val age = System.currentTimeMillis() - file.lastModified()
            if (age in 0 until effectiveTtl) {
                Log.d(TAG, "image cache hit host=${runCatching { URL(safeUrl).host }.getOrNull()} ageMs=$age ttlMs=$effectiveTtl")
                return file.absolutePath
            }
        }

        return try {
            val bytes = ImageStore.download(safeUrl, WireLimits.DEFAULT_IMAGE_MAX_BYTES.toLong())
            if (bytes.isEmpty()) return null
            FileOutputStream(file).use { it.write(bytes) }
            Log.d(TAG, "image cache refresh ok host=${runCatching { URL(safeUrl).host }.getOrNull()} bytes=${bytes.size}")
            file.absolutePath
        } catch (e: ImageStore.Failure) {
            Log.e(TAG, "image cache refresh failed url=$safeUrl error=${e.kind}")
            // too large: no file, as before; other failures keep a stale copy.
            if (e.kind != "too-large" && file.exists() && file.length() > 0) file.absolutePath else null
        }
    }

    private fun preprocessWidgetConfig(rawConfig: String): String {
        val root = runCatching { JSONObject(rawConfig) }.getOrNull() ?: return rawConfig
        cacheImagesInJson(root, ::cacheImageFromUrl)
        return root.toString()
    }

    override fun load(webView: WebView) {
        super.load(webView)
        pluginInstance = this
        // ADR 0014: watch taps the Wear OS phone module applied reach the live WebView.
        WearHooks.pendingActions = pendingActionsHook
        io.execute { runCatching { loadSurfaces() }.onFailure { Log.e(TAG, "load failed", it) } }
    }

    private val pendingActionsHook: (String) -> Unit = { group -> if (isAlive()) notifyPendingActions(group) }

    /** `getWatchStatus`: the Wear OS phone module's status, or all false without the module. */
    @Command
    fun getWatchStatus(invoke: Invoke) = onIo(invoke) {
        val status = WearHooks.status?.invoke()
            ?: JSONObject().put("supported", false).put("paired", false).put("watchAppInstalled", false)
                .put("mirroring", false).put("lastError", JSONObject.NULL)
        invoke.resolve(JSObject(status.toString()))
    }

    /** `plugins.widgets.appGroup`, else Rust's default `group.<identifier>` ([WidgetStoreKeys.defaultGroup]). */
    private var defaultGroup = WidgetStoreKeys.defaultGroup(activity.packageName)

    /**
     * Run a command body on [io]. Anything it throws rejects [invoke]: an uncaught exception
     * would end the task and leave the call unanswered.
     */
    private fun onIo(invoke: Invoke, body: () -> Unit) = io.execute {
        try {
            body()
        } catch (e: Throwable) {
            Log.e(TAG, "${invoke.command} failed", e)
            invoke.reject(e.message ?: e.javaClass.simpleName)
        }
    }

    /**
     * ADR 0010 C3: the build-time half from `plugins.widgets` (tile map, manifest controls)
     * for the tiles, slot enablement, the manifest's quick actions once, and a cold-start
     * shortcut launch.
     */
    private fun loadSurfaces() {
        val ctx = activity.applicationContext
        val cfg = runCatching { JSONObject(handle?.config ?: "{}") }.getOrDefault(JSONObject())
        // ADR 0008 §4: the hosts secrets may go to, from tauri.conf only (the worker reads them).
        val hosts = cfg.optJSONArray("secretHosts")
        Secrets.setHosts(ctx, (0 until (hosts?.length() ?: 0)).mapNotNull { hosts?.opt(it) as? String })
        // ADR 0014 §6.3: secrets go to the Wear OS watch only with this opt-in.
        Secrets.setWatchEnabled(ctx, cfg.optBoolean("watchSecrets", false))
        defaultGroup = WidgetSanitizer.sanitizeGroup(cfg.optString("appGroup"), WidgetStoreKeys.defaultGroup(ctx.packageName))
        // Cold paths (a push, a widget tap) read it before the app sets anything.
        WidgetStoreKeys.metaPrefs(ctx).edit().putString(WidgetStoreKeys.KEY_DEFAULT_GROUP, defaultGroup).apply()
        val manifest = cfg.optJSONObject("controls") ?: JSONObject()
        Tiles.configure(
            ctx,
            JSONObject().put("group", defaultGroup).put("tiles", cfg.optJSONObject("tiles"))
                .put("controls", manifest.optJSONArray("controls")),
        )
        Tiles.sync(ctx)
        Tiles.refresh(ctx)
        runCatching { Shortcuts.seed(ctx, manifest.optJSONArray("quickActions") ?: JSONArray()) }
            .onFailure { Log.w(TAG, "static quick actions not published: ${it.message}") }
        Shortcuts.deliver(ctx, activity.intent, defaultGroup)
    }

    /** Warm start from an app shortcut. */
    override fun onNewIntent(intent: Intent) {
        io.execute {
            runCatching { Shortcuts.deliver(activity.applicationContext, intent, defaultGroup) }
                .onFailure { Log.e(TAG, "shortcut launch not delivered", it) }
        }
    }

    /** `{ ids, group? }`: sync slot enablement, then redraw those tiles (after `set_controls` too). */
    @Command
    fun reloadControls(invoke: Invoke) = onIo(invoke) {
        val ctx = activity.applicationContext
        val args = invoke.getArgs()
        args.optText("group")?.let { Tiles.setGroup(ctx, it) }
        Tiles.sync(ctx)
        val ids = args.optJSONArray("ids")?.let { a -> (0 until a.length()).map { a.optString(it) } }
        Tiles.refresh(ctx, ids)
        invoke.resolve(JSObject())
    }

    /** Tiles placed in the QS panel: `{ controls: [{ id }] }`. */
    @Command
    fun getActiveControls(invoke: Invoke) {
        val ids = Tiles.active(activity.applicationContext)
        invoke.resolve(JSObject().put("controls", JSONArray(ids.map { JSONObject().put("id", it) })))
    }

    /** `{ id, slot }` → `{ result }`: `requestAddTileService` (API 33) after enabling the slot. */
    @Command
    fun requestAddControl(invoke: Invoke) {
        val args = invoke.getArgs()
        val id = args.optText("id") ?: return invoke.reject("id must not be empty")
        if (!args.has("slot") || args.isNull("slot")) {
            return invoke.reject("control \"$id\" has no tile slot: run `tauri-widgets controls` and rebuild")
        }
        if (Build.VERSION.SDK_INT < 33) return invoke.reject("Unsupported: requestAddControl needs Android 13 (API 33)")
        val ok = Tiles.requestAdd(activity.applicationContext, id, args.getInt("slot"), statusBarRequest()) {
            invoke.resolve(JSObject().put("result", it))
        }
        if (!ok) invoke.reject("control \"$id\": tile slot out of range")
    }

    @RequiresApi(33)
    private fun statusBarRequest(): (ComponentName, CharSequence, Icon, (Int) -> Unit) -> Unit = { component, label, icon, done ->
        activity.getSystemService(StatusBarManager::class.java)
            .requestAddTileService(component, label, icon, activity.mainExecutor) { done(it) }
    }

    /** `{ items: QuickAction[] }` → the dynamic shortcuts. */
    @Command
    fun setQuickActions(invoke: Invoke) = onIo(invoke) {
        val items = invoke.getArgs().optJSONArray("items") ?: JSONArray()
        if (Shortcuts.publish(activity.applicationContext, items)) invoke.resolve(JSObject())
        else invoke.reject("shortcuts not published (rate-limited, or the app has no launcher activity)")
    }

    @Command
    fun getQuickActions(invoke: Invoke) = onIo(invoke) {
        invoke.resolve(JSObject().put("items", Shortcuts.list(activity.applicationContext)))
    }

    /** `{ id }` → `{ pinned }`: the launcher's pin dialog for that dynamic shortcut. */
    @Command
    fun pinQuickAction(invoke: Invoke) = onIo(invoke) {
        val id = invoke.getArgs().optText("id") ?: return@onIo invoke.reject("id must not be empty")
        invoke.resolve(JSObject().put("pinned", Shortcuts.pin(activity.applicationContext, id)))
    }

    override fun onDestroy() {
        // The process can outlive the Activity: widget taps must queue, not go to a dead WebView.
        if (pluginInstance === this) pluginInstance = null
        if (WearHooks.pendingActions === pendingActionsHook) WearHooks.pendingActions = null
        super.onDestroy()
    }

    /** True while the WebView can receive events. */
    fun isAlive(): Boolean = !activity.isFinishing && !activity.isDestroyed

    /** Plugin event to the WebView: the JS side drains the queue and emits `widget-action`. */
    fun notifyPendingActions(group: String) {
        val event = JSObject().put("group", group)
        activity.runOnUiThread { trigger("widget-action-pending", event) }
    }

    /** Plugin event to the WebView: placements may have changed (`onWidgetLifecycle` syncs). */
    fun notifyLifecycle(group: String) {
        val event = JSObject().put("group", group)
        activity.runOnUiThread { trigger("widget-lifecycle-pending", event) }
    }

    /** Contract v3: a tap changed a placement's state in-process (`widget-state-changed`). */
    fun notifyStateChanged(widgetId: String, instance: String?, state: Any?) {
        val event = JSObject()
            .put("widgetId", widgetId)
            .put("instance", instance ?: JSONObject.NULL)
            .put("state", state ?: JSONObject.NULL)
        activity.runOnUiThread { trigger("widget-state-changed", event) }
    }

    private fun JSObject.optText(key: String): String? =
        if (!has(key) || isNull(key)) null else optString(key).takeIf { it.isNotEmpty() }

    /** `config.state` defaults of the config this scope resolves to, else the control's whose state this is. */
    private fun stateDefaults(prefs: SharedPreferences, widgetId: String, instance: String?): Any? =
        WidgetStoreKeys.lookupKeys(WidgetStoreKeys.CONFIG_PREFIX, widgetId, instance)
            .firstNotNullOfOrNull { WidgetStoreKeys.read(prefs, it) }
            ?.let { (Resolve.json(it) as? JSONObject)?.opt("state") }
            ?: Tiles.stateDefaults(activity.applicationContext, prefs, widgetId)

    /**
     * `{group, widgetId, instance?, patch | state}`: `patch` merges into that scope with the
     * `set` operators (`$toggle`, `$inc`, `$dec`), `patch: null` clears the scope, `state`
     * replaces it. Resolves `{state}` (merged).
     */
    @Command
    fun setWidgetState(invoke: Invoke) = onIo(invoke) {
        try {
            val args = invoke.getArgs()
            val widgetId = args.optText("widgetId") ?: return@onIo invoke.reject("widgetId must not be empty")
            val instance = args.optText("instance")
            val prefs = getPrefs(args.optText("group") ?: "")
            val defaults = stateDefaults(prefs, widgetId, instance)
            val full = args.optJSONObject("state")
            val patch = args.optJSONObject("patch")
            when {
                full != null -> WidgetStoreKeys.writeState(prefs, widgetId, instance, JSONObject(full.toString()), replace = true)
                patch != null -> WidgetStoreKeys.applySetLocked(prefs, widgetId, instance, defaults, patch)
                args.has("patch") -> WidgetStoreKeys.clearState(prefs, widgetId, instance)
                else -> return@onIo invoke.reject("patch must be an object or null")
            }
            val merged = WidgetStoreKeys.readState(prefs, widgetId, instance, defaults)
            val placement = instance?.toIntOrNull()
            WidgetRedraw.request("redraw:${placement ?: "all"}") { redrawFor(placement) }
            // A control may use this state (`control.<id>` / `stateOf`).
            Tiles.refresh(activity.applicationContext)
            invoke.resolve(JSObject().put("state", merged ?: JSONObject.NULL))
        } catch (e: Exception) {
            invoke.reject("Failed to set widget state: ${e.message}")
        }
    }

    @Command
    fun getWidgetState(invoke: Invoke) {
        try {
            val args = invoke.getArgs()
            val widgetId = args.optText("widgetId") ?: return invoke.reject("widgetId must not be empty")
            val instance = args.optText("instance")
            val prefs = getPrefs(args.optText("group") ?: "")
            val merged = WidgetStoreKeys.readState(prefs, widgetId, instance, stateDefaults(prefs, widgetId, instance))
            invoke.resolve(JSObject().put("state", merged ?: JSONObject.NULL))
        } catch (e: Exception) {
            invoke.reject("Failed to get widget state: ${e.message}")
        }
    }

    /** One placement (appWidgetId) or every Tauri widget: state nonce bump + update. */
    private fun redrawFor(appWidgetId: Int?) {
        val context = activity.applicationContext
        if (appWidgetId == null) {
            bumpNonceForAllWidgets()
            runBlocking { TauriGlanceWidget().updateAll(context) }
            return
        }
        runBlocking {
            val glanceId = runCatching { GlanceAppWidgetManager(context).getGlanceIdBy(appWidgetId) }.getOrNull()
                ?: return@runBlocking
            runCatching {
                updateAppWidgetState(context, glanceId) { it[NONCE_STATE_KEY] = System.currentTimeMillis().toString() }
                TauriGlanceWidget().update(context, glanceId)
            }.onFailure { e -> Log.e(TAG, "redraw $appWidgetId failed ${e.message}", e) }
        }
    }

    /** Image store folder (ADR 0008 §3); the Rust core writes it. One folder for all groups. */
    @Command
    fun imageStoreDir(invoke: Invoke) {
        invoke.resolve(JSObject().put("path", ImageStore.dir(activity.applicationContext).absolutePath))
    }

    /** `preloadImages` `url` on Android: the download, as base64, or the failure kind. Own
     *  thread: the network may not run on the UI thread, and must not hold up config writes. */
    @Command
    fun fetchImage(invoke: Invoke) {
        val args = invoke.parseArgs(FetchImageRequest::class.java)
        kotlin.concurrent.thread(name = "widget-fetch-image") {
            val out = JSObject()
            try {
                out.put("data", android.util.Base64.encodeToString(ImageStore.download(args.url, args.maxBytes), android.util.Base64.NO_WRAP))
            } catch (e: ImageStore.Failure) {
                out.put("error", e.kind)
            }
            invoke.resolve(out)
        }
    }

    /** Android 16 Live Updates: may this app post promoted notifications right now? */
    @Command
    fun canPostPromotedNotifications(invoke: Invoke) {
        invoke.resolve(JSObject().put("results", ActivityNotifications.canPostPromoted(activity.applicationContext)))
    }

    /** Opens the system page where the user allows Live Updates for this app. */
    @Command
    fun openPromotionSettings(invoke: Invoke) {
        val ok = runCatching { activity.startActivity(ActivityNotifications.promotionSettingsIntent(activity)) }.isSuccess
        invoke.resolve(JSObject().put("results", ok))
    }

    /** Store a widget secret (Keystore-encrypted); widgets fetch again. Errors never carry
     *  the name or the value. */
    @Command
    fun setWidgetSecret(invoke: Invoke) = onIo(invoke) {
        try {
            val args = invoke.parseArgs(SecretRequest::class.java)
            val ctx = activity.applicationContext
            val group = WidgetSanitizer.sanitizeGroup(args.group, ctx.packageName)
            Secrets.put(ctx, group, args.name, args.value.orEmpty())
            // Placements naming it fetch again (the worker redraws them).
            WidgetSource.secretChanged(ctx, group, args.name)
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject("widget secret: keystore error (${e.javaClass.simpleName})")
        }
    }

    @Command
    fun deleteWidgetSecret(invoke: Invoke) = onIo(invoke) {
        try {
            val args = invoke.parseArgs(SecretRequest::class.java)
            val ctx = activity.applicationContext
            val group = WidgetSanitizer.sanitizeGroup(args.group, ctx.packageName)
            val deleted = Secrets.delete(ctx, group, args.name)
            if (deleted) WidgetSource.secretChanged(ctx, group, args.name)
            invoke.resolve(JSObject().put("deleted", deleted))
        } catch (e: Exception) {
            invoke.reject("widget secret: delete failed (${e.javaClass.simpleName})")
        }
    }

    /** `refreshWidgetSource {group, widgetId, instance?}`: the refresh tap's fetch, for one
     *  placement or every placement of the widget (ADR 0008 §5). */
    @Command
    fun refreshWidgetSource(invoke: Invoke) = onIo(invoke) {
        try {
            val args = invoke.getArgs()
            val ctx = activity.applicationContext
            val widgetId = args.optText("widgetId") ?: return@onIo invoke.reject("widgetId must not be empty")
            val group = WidgetSanitizer.sanitizeGroup(args.optText("group") ?: "", ctx.packageName)
            val instances = args.optText("instance")?.let { listOf<String?>(it) } ?: WidgetReceivers.ids(ctx)
                .map { Placement.read(ctx, it) }
                .filter { it.group == group && it.widgetId == widgetId }
                .map { it.instance }
                .distinct()
            invoke.resolve(JSObject().put("outcome", WidgetSource.refreshNow(ctx, group, widgetId, instances)))
        } catch (e: Exception) {
            invoke.reject("refreshWidgetSource failed: ${e.message}")
        }
    }

    @Command
    fun setItems(invoke: Invoke) = onIo(invoke) { setItemsNow(invoke) }

    private fun setItemsNow(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(SetItemsRequest::class.java)
            val safeKey = WidgetSanitizer.sanitizeKey(args.key)
            val prefs = getPrefs(args.group)
            val editor = prefs.edit()
            var value = args.value
            if (WidgetStoreKeys.isConfigKey(safeKey)) {
                value = preprocessWidgetConfig(value)
            }
            editor.putString(safeKey, WidgetCodec.pack(value))
            bumpMetaNonce(editor, prefs)
            editor.apply()
            if (WidgetStoreKeys.isConfigKey(safeKey)) {
                val safeGroup = WidgetSanitizer.sanitizeGroup(args.group, activity.applicationContext.packageName)
                val widgetId = safeKey.removePrefix(WidgetStoreKeys.CONFIG_PREFIX)
                getMetaPrefs().edit()
                    .putString(WidgetStoreKeys.KEY_ACTIVE_GROUP, safeGroup)
                    .putString(WidgetStoreKeys.KEY_ACTIVE_WIDGET_ID, widgetId)
                    .apply()
                WidgetRedraw.request("sync:$safeGroup:$widgetId") { syncConfigToGlanceState(safeGroup, widgetId, value) }
                // Reload is owned by the Rust mobile layer (`skipReload`); do not force here.
            } else if (safeKey.startsWith(WidgetStoreKeys.DATA_PREFIX)) {
                // A running Glance session recomposes only on a state change; WidgetRoot then re-reads data.
                WidgetRedraw.request("nonce:all") { bumpNonceForAllWidgets() }
            }
            invoke.resolve(JSObject().put("results", true))
        } catch (e: Exception) {
            invoke.reject("Failed to set item: ${e.message}")
        }
    }

    @Command
    fun getItems(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(GetItemsRequest::class.java)
            val safeKey = WidgetSanitizer.sanitizeKey(args.key)
            val value = getPrefs(args.group).getString(safeKey, null)?.let { WidgetCodec.text(it) }
            invoke.resolve(JSObject().put("results", value))
        } catch (e: Exception) {
            invoke.reject("Failed to get item: ${e.message}")
        }
    }

    @Command
    fun setRegisterWidget(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(SetRegisterWidgetRequest::class.java)
            if (args.widgets.isEmpty()) {
                invoke.reject("widgets must be a non-empty array")
                return
            }
            getMetaPrefs().edit()
                .putStringSet(WidgetStoreKeys.KEY_REGISTERED, args.widgets.toSet())
                .apply()
            invoke.resolve(JSObject().put("results", true))
        } catch (e: Exception) {
            invoke.reject("Failed to register widgets: ${e.message}")
        }
    }

    @Command
    fun reloadAllTimelines(invoke: Invoke) = onIo(invoke) { reloadAllTimelinesNow(invoke) }

    private fun reloadAllTimelinesNow(invoke: Invoke) {
        try {
            Log.d(TAG, "reloadAllTimelines requested")
            WidgetRedraw.request("reload") { reloadGenericWidgets() }
            invoke.resolve(JSObject().put("results", true))
        } catch (e: Exception) {
            Log.e(TAG, "reloadAllTimelines failed ${e.message}", e)
            invoke.reject("Failed to reload all timelines: ${e.message}")
        }
    }

    @Command
    fun reloadTimelines(invoke: Invoke) = onIo(invoke) { reloadTimelinesNow(invoke) }

    private fun reloadTimelinesNow(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(ReloadTimelinesRequest::class.java)
            Log.d(TAG, "reloadTimelines requested ofKind=${args.ofKind}")
            val registered = getMetaPrefs().getStringSet(WidgetStoreKeys.KEY_REGISTERED, null)
            if (!registered.isNullOrEmpty() && !registered.contains(args.ofKind)) {
                Log.d(TAG, "reloadTimelines skipped: ofKind not in registered set")
                invoke.resolve(JSObject().put("results", false))
                return
            }
            WidgetRedraw.request("reload") { reloadGenericWidgets() }
            invoke.resolve(JSObject().put("results", true))
        } catch (e: Exception) {
            Log.e(TAG, "reloadTimelines failed ${e.message}", e)
            invoke.reject("Failed to reload timeline: ${e.message}")
        }
    }

    @Command
    fun requestWidget(invoke: Invoke) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) {
            invoke.reject("requestWidget requires Android O (API 26) or higher")
            return
        }

        try {
            val context = activity.applicationContext
            val componentName = ComponentName(context, TauriGlanceWidgetReceiver::class.java)
            val appWidgetManager = AppWidgetManager.getInstance(context)

            if (!appWidgetManager.isRequestPinAppWidgetSupported) {
                invoke.reject("Widget pinning is not supported on this launcher")
                return
            }

            // No success broadcast: the new placement reports itself through the receiver.
            val successCallback: PendingIntent? = null

            // The pin dialog shows the stored config; composing it is off the main thread.
            io.execute {
                try {
                    val sent = runBlocking {
                        GlanceAppWidgetManager(context).requestPinGlanceAppWidget(
                            receiver = TauriGlanceWidgetReceiver::class.java,
                            preview = PinPreviewWidget(),
                            successCallback = successCallback,
                        )
                    }
                    if (!sent) appWidgetManager.requestPinAppWidget(componentName, null, successCallback)
                    invoke.resolve(JSObject().put("results", true))
                } catch (e: Exception) {
                    invoke.reject("Failed to request widget: ${e.message}")
                }
            }
        } catch (e: Exception) {
            invoke.reject("Failed to request widget: ${e.message}")
        }
    }

    @Command
    fun setWidgetConfig(invoke: Invoke) = onIo(invoke) { setWidgetConfigNow(invoke) }

    private fun setWidgetConfigNow(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(SetWidgetConfigRequest::class.java)
            if (args.widgetId.isBlank()) {
                invoke.reject("widgetId must not be empty")
                return
            }
            val safeGroup = WidgetSanitizer.sanitizeGroup(args.group, activity.applicationContext.packageName)
            val processedConfig = preprocessWidgetConfig(args.config)
            val key = WidgetStoreKeys.configKey(args.widgetId)
            // `weather#42`: config of placement appWidgetId 42 only.
            val (logicalId, instance) = WidgetStoreKeys.splitScoped(args.widgetId)
            Log.d(
                TAG,
                "setWidgetConfig group=$safeGroup widgetId=${args.widgetId} rawLen=${args.config.length} " +
                    "processedLen=${processedConfig.length}"
            )
            val prefs = WidgetStoreKeys.prefs(activity.applicationContext, safeGroup)
            val previous = WidgetStoreKeys.read(prefs, key)
            if (previous == processedConfig) {
                // Same bytes after prefetch — skip nonce bump / Glance sync / reload.
                getMetaPrefs().edit()
                    .putString(WidgetStoreKeys.KEY_ACTIVE_GROUP, safeGroup)
                    .putString(WidgetStoreKeys.KEY_ACTIVE_WIDGET_ID, logicalId)
                    .apply()
                invoke.resolve(JSObject().put("results", true))
                return
            }
            val editor = prefs.edit()
            editor.putString(key, WidgetCodec.pack(processedConfig))
            bumpMetaNonce(editor, prefs)
            editor.apply()
            getMetaPrefs().edit()
                .putString(WidgetStoreKeys.KEY_ACTIVE_GROUP, safeGroup)
                .putString(WidgetStoreKeys.KEY_ACTIVE_WIDGET_ID, logicalId)
                .apply()
            // The redraw runs off this queue: the command is done once the store holds the config.
            if (instance == null) {
                WidgetRedraw.request("sync:$safeGroup:$logicalId") { syncConfigToGlanceState(safeGroup, logicalId, processedConfig) }
            } else {
                // Mapped now (a store write): a recompose before the redraw resolves this id.
                instance.toIntOrNull()?.let { WidgetStoreKeys.bindInstance(activity.applicationContext, it, logicalId, safeGroup) }
                WidgetRedraw.request("instance:$instance") { syncInstanceState(instance.toIntOrNull(), logicalId, safeGroup, processedConfig) }
            }
            val previewPublished = WidgetPreviews.publish(activity.applicationContext)
            // Reload is owned by the Rust mobile layer (`skipReload`); do not force here.
            invoke.resolve(JSObject().put("results", true).put("previewPublished", previewPublished))
        } catch (e: Exception) {
            Log.e(TAG, "setWidgetConfig failed ${e.message}", e)
            invoke.reject("Failed to set widget config: ${e.message}")
        }
    }

    private fun syncConfigToGlanceState(group: String, widgetId: String, config: String) {
        val context = activity.applicationContext
        val all = WidgetReceivers.ids(context)
        val ids = all.toMutableList()
        // Prefer recently-confirmed live instances from receipts.
        val live = WidgetReceipts.liveInstances(context, group, widgetId)
        if (live.isNotEmpty()) {
            ids.retainAll(live.toSet())
            // Always include currently mapped ids for this widgetId even if receipt aged out.
            for (id in all) {
                if (WidgetStoreKeys.mappedWidgetId(context, id) == widgetId && id !in ids) {
                    ids.add(id)
                }
            }
        }
        Log.d(TAG, "syncConfigToGlanceState widgetId=$widgetId appWidgetIds=${ids.size} live=${live.size} cfgHash=${cfgHash(config)}")

        runBlocking {
            val manager = GlanceAppWidgetManager(context)
            var idSuccess = 0
            var matched = 0
            var boundUnmapped = 0
            val hasMappedTarget = ids.any { WidgetStoreKeys.mappedWidgetId(context, it) == widgetId }
                || all.any { WidgetStoreKeys.mappedWidgetId(context, it) == widgetId }
            var claimedUnmapped = false
            val allIds = if (ids.isEmpty()) {
                all.toList()
            } else {
                ids
            }
            val groupPrefs = context.getSharedPreferences(group, Context.MODE_PRIVATE)
            for (appWidgetId in allIds) {
                // A placement with its own config keeps it (see TauriGlanceWidget.WidgetRoot).
                if (groupPrefs.contains(WidgetStoreKeys.configKey(WidgetStoreKeys.scopedId(widgetId, WidgetStoreKeys.placementInstance(context, appWidgetId))))) {
                    continue
                }
                val mapped = WidgetStoreKeys.mappedWidgetId(context, appWidgetId)
                val shouldUpdate = when {
                    mapped == widgetId && WidgetStoreKeys.mappedGroup(context, appWidgetId).let { g ->
                        g.isNullOrBlank() || g == group
                    } -> true
                    live.contains(appWidgetId) && WidgetStoreKeys.mappedGroup(context, appWidgetId).let { g ->
                        g.isNullOrBlank() || g == group
                    } -> true
                    // No instance yet for this logical id: claim exactly one unmapped slot.
                    mapped.isNullOrBlank() && !hasMappedTarget && !claimedUnmapped -> {
                        WidgetStoreKeys.bindInstance(context, appWidgetId, widgetId, group)
                        claimedUnmapped = true
                        boundUnmapped += 1
                        true
                    }
                    else -> false
                }
                if (!shouldUpdate) continue
                matched += 1
                val glanceId = runCatching { manager.getGlanceIdBy(appWidgetId) }.getOrNull() ?: continue
                runCatching {
                    updateAppWidgetState(context, glanceId) { prefs ->
                        prefs[CONFIG_STATE_KEY] = config
                        prefs[NONCE_STATE_KEY] = System.currentTimeMillis().toString()
                    }
                }.onSuccess { idSuccess += 1 }
                 .onFailure { e -> Log.e(TAG, "updateAppWidgetState by appWidgetId=$appWidgetId failed ${e.message}", e) }
            }
            Log.d(
                TAG,
                "syncConfigToGlanceState done matched=$matched boundUnmapped=$boundUnmapped idSuccess=$idSuccess"
            )
        }
    }

    /** Instance config: refresh only that placement (its own prefs key is already written). */
    private fun syncInstanceState(appWidgetId: Int?, widgetId: String, group: String, config: String) {
        if (appWidgetId == null) return
        val context = activity.applicationContext
        // Map now: an unmapped placement would otherwise resolve another widgetId and miss its own config.
        WidgetStoreKeys.bindInstance(context, appWidgetId, widgetId, group)
        runBlocking {
            val glanceId = runCatching { GlanceAppWidgetManager(context).getGlanceIdBy(appWidgetId) }.getOrNull()
                ?: return@runBlocking
            runCatching {
                updateAppWidgetState(context, glanceId) { prefs ->
                    prefs[CONFIG_STATE_KEY] = config
                    prefs[NONCE_STATE_KEY] = System.currentTimeMillis().toString()
                }
                TauriGlanceWidget().update(context, glanceId)
            }.onFailure { e -> Log.e(TAG, "syncInstanceState $appWidgetId failed ${e.message}", e) }
        }
    }

    /** Placed widgets: one entry per appWidgetId (exact). */
    @Command
    fun getActiveWidgets(invoke: Invoke) {
        try {
            val arr = activePlacements(activity.applicationContext)
            invoke.resolve(JSObject().put("widgets", arr).put("exactInstances", true))
        } catch (e: Exception) {
            invoke.reject("getActiveWidgets failed: ${e.message}")
        }
    }

    @Command
    fun startActivity(invoke: Invoke) = onIo(invoke) { postActivity(invoke, start = true) }

    @Command
    fun updateActivity(invoke: Invoke) = onIo(invoke) { postActivity(invoke, start = false) }

    private fun postActivity(invoke: Invoke, start: Boolean) {
        try {
            val args = invoke.getArgs()
            // The parsed object itself: a copy (getJSObject + toString + parse) cost ~3 ms per update.
            val content = args.optJSONObject("content") ?: throw IllegalArgumentException("activity content is missing")
            val group = args.getString("group") ?: ""
            val context = activity.applicationContext
            val id = content.optString("id")
            // `applied: false`: dropped as stale (`timestamp` older than the last applied one).
            // An update of an ended / swiped-away activity throws "not running".
            val applied = ActivityNotifications.post(context, content, group, start)
            if (start) {
                invoke.resolve(JSObject().put("id", id).put("surface", "android").put("applied", applied))
            } else {
                invoke.resolve(JSObject().put("results", true).put("applied", applied))
            }
        } catch (e: Exception) {
            invoke.reject(e.message ?: "activity failed")
        }
    }

    // Same `io` queue as start/update, so an end never overtakes a queued start.
    @Command
    fun endActivity(invoke: Invoke) = onIo(invoke) {
        // `{id, dismissAfterMs?, content?, dismissalPolicy?}` (Rust `end_activity_with`).
        val args = invoke.getArgs()
        val id = args.optString("id")
        val final = args.optJSONObject("content")?.let { JSONObject(it.toString()) }
        val afterMs = if (args.isNull("dismissAfterMs")) null else args.optLong("dismissAfterMs")
        val policy = if (args.isNull("dismissalPolicy")) null else args.optString("dismissalPolicy")
        invoke.resolve(JSObject().put("ended", ActivityNotifications.end(activity.applicationContext, id, final, afterMs, policy)))
    }

    @Command
    fun listActivities(invoke: Invoke) = onIo(invoke) {
        val ids = org.json.JSONArray(ActivityNotifications.list(activity.applicationContext))
        invoke.resolve(JSObject().put("ids", ids))
    }

    private fun resolveActiveGroupForReload(): String {
        val active = getMetaPrefs().getString(WidgetStoreKeys.KEY_ACTIVE_GROUP, null)
        if (!active.isNullOrBlank()) return active
        return defaultGroup
    }

    private fun resolveActiveWidgetId(): String {
        return getMetaPrefs().getString(WidgetStoreKeys.KEY_ACTIVE_WIDGET_ID, null) ?: "default"
    }

    private fun activeConfigKey(): String = WidgetStoreKeys.configKey(resolveActiveWidgetId())

    private fun bumpNonceForAllWidgets() {
        runBlocking { bumpWidgetNonces(activity.applicationContext) }
    }

    @Command
    fun getWidgetConfig(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(GetWidgetConfigRequest::class.java)
            val widgetId = args.widgetId.ifBlank { "default" }
            val value = getPrefs(args.group).getString(WidgetStoreKeys.configKey(widgetId), null)?.let { WidgetCodec.text(it) }
            invoke.resolve(JSObject().put("results", value))
        } catch (e: Exception) {
            invoke.reject("Failed to get widget config: ${e.message}")
        }
    }

    @Command
    fun widgetAction(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(WidgetActionRequest::class.java)
            val result = JSObject()
            result.put("action", args.action)
            result.put("payload", args.payload)
            result.put("ts", System.currentTimeMillis())
            result.put("widgetId", "")
            result.put("group", "")
            trigger("widget-action", result)
            invoke.resolve(JSObject().put("results", true))
        } catch (e: Exception) {
            invoke.reject("Failed to emit widget action: ${e.message}")
        }
    }

    @Command
    fun pollPendingActions(invoke: Invoke) = onIo(invoke) { pollPendingActionsNow(invoke) }

    private fun pollPendingActionsNow(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(PollPendingRequest::class.java)
            val prefs = getPrefs(args.group)
            // Only the streams the host's gate has open; the rest stays queued (ADR 0012 core 6).
            val open = args.streams?.toSet() ?: setOf("action", "state")
            val arr = synchronized(WidgetStoreKeys.STORE_LOCK) {
                val pending = WidgetStoreKeys.read(prefs, WidgetStoreKeys.PENDING_ACTIONS) ?: "[]"
                val queue = try { org.json.JSONArray(pending) } catch (_: Exception) { org.json.JSONArray() }
                val (taken, kept) = WidgetStoreKeys.takePending(queue, open)
                if (taken.length() > 0) {
                    val editor = prefs.edit()
                    WidgetStoreKeys.put(editor, WidgetStoreKeys.PENDING_ACTIONS, kept.toString())
                    bumpMetaNonce(editor, prefs)
                    editor.commit()
                }
                taken
            }
            val out = org.json.JSONArray()
            if (arr.length() > 0) {
                for (i in 0 until arr.length()) {
                    val item = arr.opt(i)
                    var actionName: String? = null
                    var payload: String? = null
                    var widgetId = ""
                    var group = args.group
                    var ts = System.currentTimeMillis()
                    var instance: String? = null
                    if (item is org.json.JSONObject) {
                        actionName = if (item.has("action") && !item.isNull("action")) {
                            item.optString("action", "")
                        } else null
                        payload = if (item.has("payload") && !item.isNull("payload")) {
                            item.optString("payload", "")
                        } else null
                        widgetId = item.optString("widgetId", "")
                        group = item.optString("group", args.group)
                        ts = item.optLong("ts", ts)
                        instance = item.optString("instance", "").ifEmpty { null }
                    } else if (item is String) {
                        actionName = item
                    }
                    if (actionName.isNullOrEmpty()) continue
                    val event = org.json.JSONObject()
                    event.put("action", actionName)
                    event.put("payload", payload)
                    event.put("ts", ts)
                    event.put("widgetId", widgetId)
                    event.put("group", group)
                    if (instance != null) event.put("instance", instance)
                    out.put(event)
                }
            }
            invoke.resolve(JSObject().put("results", out))
        } catch (e: Exception) {
            invoke.reject("Failed to poll actions: ${e.message}")
        }
    }

    @Command
    fun reportReceipt(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(ReportReceiptRequest::class.java)
            val receipt = JSONObject(args.receiptJson.ifBlank { "{}" })
            WidgetReceipts.write(activity.applicationContext, receipt)
            invoke.resolve(JSObject().put("results", true))
        } catch (e: Exception) {
            Log.e(TAG, "reportReceipt failed ${e.message}", e)
            invoke.reject("Failed to report receipt: ${e.message}")
        }
    }

    @Command
    fun getWidgetDiagnostics(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(GroupOnlyRequest::class.java)
            val arr = WidgetReceipts.list(activity.applicationContext, args.group)
            invoke.resolve(JSObject().put("results", arr))
        } catch (e: Exception) {
            invoke.reject("Failed to get diagnostics: ${e.message}")
        }
    }

    @Suppress("DEPRECATION")
    private fun reloadGenericWidgets() {
        try {
            val context = activity.applicationContext
            val activeGroup = resolveActiveGroupForReload()
            val cfg = WidgetStoreKeys.read(context.getSharedPreferences(activeGroup, Context.MODE_PRIVATE), activeConfigKey())
            Log.d(TAG, "reloadGenericWidgets activeGroup=$activeGroup prefsCfgHash=${cfgHash(cfg)}")
            if (!cfg.isNullOrBlank()) {
                syncConfigToGlanceState(activeGroup, resolveActiveWidgetId(), cfg)
            }
            // Every placement (own-config ones too) must see a state change to recompose.
            bumpNonceForAllWidgets()
            runBlocking {
                val widget = TauriGlanceWidget()
                Log.d(TAG, "reloadGenericWidgets updateAll start")
                widget.updateAll(context)
                Log.d(TAG, "reloadGenericWidgets updateAll done")
            }
        } catch (e: Exception) {
            Log.e(TAG, "reloadGenericWidgets failed ${e.message}", e)
        }
    }
}
