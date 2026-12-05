package git.s00d.widgets

import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.drawable.Icon
import android.net.Uri
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.util.Log
import git.s00d.widgets.ControlConfigField as F
import org.json.JSONArray
import org.json.JSONObject

/** JSON text of a payload as the action queue carries it (Rust `Value::to_string`); null when absent. */
internal fun jsonText(v: Any?): String? = when (v) {
    null, JSONObject.NULL -> null
    is String -> JSONObject.quote(v)
    else -> v.toString()
}

/** Port of `resolve::resolve_control` (ADR 0010): what a control shows. Pinned by `CorpusControls`. */
object TileDisplay {
    data class Display(val title: String, val value: String?, val symbol: String, val isOn: Boolean?, val tint: Any?)

    private val DISPLAY = listOf(F.TITLE, F.VALUE_LABEL, F.SYSTEM_NAME, F.SYSTEM_NAME_ON, F.TINT, F.IS_ON, F.BIND)
    private val SCOPE = listOf(F.STRINGS, F.DEFAULT_LOCALE)

    /** [ctx] carries `data` / `state` already merged over the control's own defaults. */
    fun resolve(config: JSONObject, ctx: Resolve.Context): Display {
        fun pick(keys: List<String>) = JSONObject().also { o -> keys.forEach { k -> if (config.has(k)) o.put(k, config.opt(k)) } }
        val r = Resolve.resolveValue(pick(DISPLAY), ctx, pick(SCOPE)) as? JSONObject ?: JSONObject()
        fun text(k: String) = r.opt(k) as? String
        val isOn = if (config.opt(F.KIND) == "toggle") r.opt(F.IS_ON) as? Boolean ?: false else null
        val value = when (val v = r.opt(F.VALUE_LABEL)) {
            is String -> v
            is JSONObject -> v.opt(if (isOn == true) "on" else "off") as? String
            else -> null
        }
        val symbol = text(F.SYSTEM_NAME_ON)?.takeIf { isOn == true && it.isNotEmpty() } ?: text(F.SYSTEM_NAME) ?: ""
        val tint = r.opt(F.TINT)?.takeIf { it != JSONObject.NULL }
        return Display(text(F.TITLE) ?: "", value, symbol, isOn, tint)
    }
}

/** Port of `surfaces::control_tap`: what a tap writes and sends. */
object ControlTap {
    data class Tap(val stateWidget: String, val patch: JSONObject, val action: String?, val payload: Any?)

    /** Widget id whose state the control uses: `stateOf` or `control.<id>`. */
    fun stateWidget(config: JSONObject): String = config.opt(F.STATE_OF) as? String ?: "control." + config.optString(F.ID)

    /** A toggle passes its new value, a button null. */
    fun of(config: JSONObject, value: Boolean?): Tap {
        val patch = JSONObject((config.optJSONObject(F.SET) ?: JSONObject()).toString())
        val key = (config.optJSONObject(F.BIND)?.opt(F.IS_ON) as? String)?.takeIf { it.startsWith("state.") }?.substring(6)
        if (config.opt(F.KIND) == "toggle" && key != null && value != null) patch.put(key, value)
        return Tap(stateWidget(config), patch, config.opt(F.ACTION) as? String, config.opt(F.PAYLOAD)?.takeIf { it != JSONObject.NULL })
    }
}

/**
 * Quick Settings tiles (ADR 0010 C3). Slots `TauriTile1…4` are declared disabled in the
 * library manifest; the build-time half (`plugins.widgets.tiles` / `controls`, the group)
 * lives in meta prefs key `surfaces`, written only by the plugin ([configure], [setGroup]).
 * A tile runs without Rust, so it reads that, the group's `controls` (Rust's) and the state store.
 */
object Tiles {
    const val SLOTS = 4
    private const val TAG = "TauriTiles"
    private const val META_SURFACES = "surfaces"
    private const val META_ADDED = "tiles_added"
    private const val CONTROLS_KEY = "controls"

    fun component(context: Context, slot: Int) = ComponentName(context.packageName, "git.s00d.widgets.TauriTile$slot")

    private fun meta(context: Context) = WidgetStoreKeys.metaPrefs(context)

    private fun surfaces(context: Context): JSONObject =
        Resolve.json(meta(context).getString(META_SURFACES, null)) as? JSONObject ?: JSONObject()

    /** `{ group?, tiles: {id: slot}, controls: [manifest ControlConfig] }` from the plugin config; a group set before is kept. */
    fun configure(context: Context, s: JSONObject) {
        val out = JSONObject()
            .put("tiles", s.optJSONObject("tiles") ?: JSONObject())
            .put("controls", s.optJSONArray("controls") ?: JSONArray())
        (surfaces(context).opt("group") as? String ?: s.opt("group") as? String)?.let { out.put("group", it) }
        meta(context).edit().putString(META_SURFACES, out.toString()).commit()
    }

    /** The group `set_controls` wrote the runtime controls to. */
    fun setGroup(context: Context, group: String) {
        meta(context).edit().putString(META_SURFACES, surfaces(context).put("group", group).toString()).commit()
    }

    private fun groupOf(context: Context, s: JSONObject) =
        WidgetSanitizer.sanitizeGroup(s.optString("group"), "group." + context.packageName.replace('_', '-'))

    private fun idOf(s: JSONObject, slot: Int): String? =
        s.optJSONObject("tiles")?.let { t -> t.keys().asSequence().firstOrNull { t.optInt(it) == slot } }

    private fun built(s: JSONObject, id: String): JSONObject? {
        val a = s.optJSONArray("controls") ?: return null
        return (0 until a.length()).mapNotNull { a.optJSONObject(it) }.firstOrNull { it.optString(F.ID) == id }
    }

    /** Ids of the slots that hold a manifest control, by slot. */
    private fun used(s: JSONObject): Map<Int, String> =
        (1..SLOTS).mapNotNull { slot -> idOf(s, slot)?.takeIf { built(s, it) != null }?.let { slot to it } }.toMap()

    /** Enable the slots the tile map gives to manifest controls, disable the rest (a disabled one is hidden from the QS editor). */
    fun sync(context: Context): List<Int> {
        val on = used(surfaces(context)).keys.sorted()
        val pm = context.packageManager
        for (slot in 1..SLOTS) {
            val want = if (slot in on) PackageManager.COMPONENT_ENABLED_STATE_ENABLED else PackageManager.COMPONENT_ENABLED_STATE_DISABLED
            val c = component(context, slot)
            if (pm.getComponentEnabledSetting(c) != want) pm.setComponentEnabledSetting(c, want, PackageManager.DONT_KILL_APP)
        }
        Log.i(TAG, "sync enabled=$on")
        return on
    }

    /** Ask the system to rebind the used tiles ([ids]: only those controls). */
    fun refresh(context: Context, ids: Collection<String>? = null) {
        for ((slot, id) in used(surfaces(context))) {
            if (ids == null || id in ids) runCatching { TileService.requestListeningState(context, component(context, slot)) }
        }
    }

    class Control(val id: String, val group: String, val config: JSONObject, val displayName: String)

    /** The control in [slot]: Rust's runtime entry of the same shape, else the manifest default. */
    fun control(context: Context, slot: Int): Control? {
        val s = surfaces(context)
        val id = idOf(s, slot) ?: return null
        val built = built(s, id) ?: return null
        val group = groupOf(context, s)
        return Control(id, group, effective(prefs(context, group), built), built.optString(F.DISPLAY_NAME))
    }

    /** Rust's stored runtime entry of [built]'s id in [groupPrefs] when it has the same shape, else [built]. */
    private fun effective(groupPrefs: android.content.SharedPreferences, built: JSONObject): JSONObject =
        (Resolve.json(groupPrefs.getString(CONTROLS_KEY, null)) as? JSONObject)?.optJSONObject(built.optString(F.ID))
            ?.takeIf { it.opt(F.KIND) == built.opt(F.KIND) && it.optBoolean(F.CONFIGURABLE) == built.optBoolean(F.CONFIGURABLE) }
            ?: built

    /**
     * `state` defaults of the manifest control whose state widget is [widgetId] (runtime entry
     * in [groupPrefs] first), as Rust's `control_state_defaults`: `setWidgetState`'s
     * operators start from them when the widget has no config of its own.
     */
    fun stateDefaults(context: Context, groupPrefs: android.content.SharedPreferences, widgetId: String): Any? {
        val a = surfaces(context).optJSONArray("controls") ?: return null
        return (0 until a.length()).mapNotNull { a.optJSONObject(it) }
            .map { effective(groupPrefs, it) }
            .firstOrNull { ControlTap.stateWidget(it) == widgetId }
            ?.opt(F.STATE)?.takeIf { it != JSONObject.NULL }
    }

    private fun prefs(context: Context, group: String) = context.getSharedPreferences(group, Context.MODE_PRIVATE)

    private fun display(context: Context, c: Control): TileDisplay.Display {
        val state = WidgetStoreKeys.readState(prefs(context, c.group), ControlTap.stateWidget(c.config), null, c.config.opt(F.STATE))
        val env = JSONObject().put("family", "control").put("platform", "android")
        val ctx = Resolve.Context(System.currentTimeMillis(), currentLocaleTag(context), null, c.config.opt(F.DATA), state, env)
        return TileDisplay.resolve(c.config, ctx)
    }

    /** What a tile shows; `symbol` null when the slot has no control. */
    class View(val label: String, val subtitle: String?, val state: Int, val symbol: String?)

    fun view(context: Context, slot: Int): View {
        val c = control(context, slot) ?: return View("", null, Tile.STATE_UNAVAILABLE, null)
        val d = display(context, c)
        return View(d.title.ifEmpty { c.displayName }, d.value, if (d.isOn == true) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE, d.symbol)
    }

    fun icon(context: Context, symbol: String?): Icon? =
        symbol?.takeIf { it.isNotEmpty() }?.let { drawSystemIconBitmap(context, it, 24, Color.WHITE) }?.let { Icon.createWithBitmap(it) }

    fun show(context: Context, tile: Tile, v: View) {
        tile.label = v.label
        if (Build.VERSION.SDK_INT >= 29) tile.subtitle = v.subtitle
        tile.state = v.state
        icon(context, v.symbol)?.let { tile.icon = it }
        tile.updateTile()
    }

    /**
     * A tap on [slot]: the state patch through the store lock, the action queued with
     * `widgetId: "control.<id>"`, and the intent `open` asks for (null: none). The caller
     * starts it and redraws.
     */
    fun tap(context: Context, slot: Int): Intent? {
        val c = control(context, slot) ?: return null
        val tap = ControlTap.of(c.config, display(context, c).isOn?.let { !it })
        val live = WidgetBridgePlugin.pluginInstance?.takeIf { it.isAlive() }
        // `{{state.…}}` in `set` / `action` / `payload` fills from the state right before the tap.
        val fields = JSONObject().put("set", tap.patch).put("action", tap.action).put("payload", tap.payload)
        val (filled, merged) = WidgetStoreKeys.tapLocked(prefs(context, c.group), c.group, tap.stateWidget, null, c.config.opt(F.STATE), fields)
        if (merged != null) {
            live?.notifyStateChanged(tap.stateWidget, null, merged)
            // Widgets may share the state (`stateOf`): the scheduler's redraw path.
            context.sendBroadcast(Intent(context, WidgetTickReceiver::class.java))
        }
        val widgetId = "control." + c.id
        // Null: queued behind an action the app has not taken (`$tap`).
        var queued = filled == null
        (filled?.opt("action") as? String)?.takeIf { it.isNotEmpty() }?.let {
            WidgetStoreKeys.enqueueAction(context, c.group, it, jsonText(filled.opt("payload")), widgetId)
            queued = true
        }
        val open = c.config.optJSONObject(F.OPEN)
        val url = (open?.opt("url") as? String)?.takeIf { it.isNotBlank() }
        val intent = when {
            open == null -> null
            url != null -> Intent(Intent.ACTION_VIEW, Uri.parse(url))
            else -> {
                WidgetStoreKeys.enqueueAction(context, c.group, "\$open", null, widgetId)
                queued = true
                context.packageManager.getLaunchIntentForPackage(context.packageName)
            }
        }?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (queued) live?.notifyPendingActions(c.group)
        Log.i(TAG, "tap $widgetId patch=${tap.patch} action=${tap.action} open=${intent != null}")
        return intent
    }

    /** `requestAddTileService` through [system] (component, label, icon, done), after enabling the slot; false for a bad slot. */
    fun requestAdd(
        context: Context,
        id: String,
        slot: Int,
        system: (ComponentName, CharSequence, Icon, (Int) -> Unit) -> Unit,
        done: (Int) -> Unit,
    ): Boolean {
        if (slot !in 1..SLOTS) return false
        val component = component(context, slot)
        context.packageManager.setComponentEnabledSetting(component, PackageManager.COMPONENT_ENABLED_STATE_ENABLED, PackageManager.DONT_KILL_APP)
        val c = control(context, slot)
        val label = c?.displayName?.ifEmpty { null } ?: id
        val icon = icon(context, c?.let { display(context, it).symbol }) ?: Icon.createWithResource(context, R.drawable.tauri_widgets_tile)
        system(component, label, icon, done)
        return true
    }

    /** A tile was added to / removed from the QS panel ([TauriTileService] callbacks). */
    fun placed(context: Context, slot: Int, added: Boolean) {
        val id = idOf(surfaces(context), slot) ?: return
        synchronized(WidgetStoreKeys.STORE_LOCK) {
            val ids = meta(context).getStringSet(META_ADDED, emptySet())!!.toMutableSet()
            if (added) ids.add(id) else ids.remove(id)
            meta(context).edit().putStringSet(META_ADDED, ids).commit()
        }
    }

    /** Placed tiles that still hold a manifest control (`getActiveControls`). */
    fun active(context: Context): List<String> {
        val ids = meta(context).getStringSet(META_ADDED, emptySet())!!
        return used(surfaces(context)).values.filter { it in ids }.sorted()
    }
}

/** One Quick Settings tile slot; the manifest declares four ([TauriTile1]…[TauriTile4]). */
abstract class TauriTileService(private val slot: Int) : TileService() {
    override fun onStartListening() {
        super.onStartListening()
        draw()
    }

    override fun onClick() {
        val c = Tiles.control(this, slot) ?: return
        val run = Runnable {
            Tiles.tap(this, slot)?.let { open(it) }
            draw()
        }
        if (c.config.optBoolean(F.REQUIRES_AUTH) && isLocked) unlockAndRun(run) else run.run()
    }

    override fun onTileAdded() = Tiles.placed(this, slot, true)

    override fun onTileRemoved() = Tiles.placed(this, slot, false)

    private fun draw() {
        val tile = qsTile ?: return
        Tiles.show(this, tile, Tiles.view(this, slot))
    }

    private fun open(intent: Intent) {
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(PendingIntent.getActivity(this, slot, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(intent)
        }
    }
}

class TauriTile1 : TauriTileService(1)
class TauriTile2 : TauriTileService(2)
class TauriTile3 : TauriTileService(3)
class TauriTile4 : TauriTileService(4)
