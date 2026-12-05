package git.s00d.widgets

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProviderInfo
import android.content.Context
import android.util.Log
import android.widget.RemoteViews
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.datastore.preferences.core.Preferences
import androidx.glance.LocalSize
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.appWidgetBackground
import androidx.glance.appwidget.SizeMode
import androidx.glance.GlanceModifier
import androidx.glance.currentState
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.provideContent
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.fillMaxHeight
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.padding
import androidx.glance.state.PreferencesGlanceStateDefinition
import androidx.glance.text.Text
import org.json.JSONArray
import org.json.JSONObject

/** Collect rendered / skipped element types for receipts (thread-local per compose pass). */
internal object RenderTrace {
    // Not ThreadLocal.withInitial: that is API 26, minSdk is 23.
    private val rendered = object : ThreadLocal<MutableList<String>>() {
        override fun initialValue() = mutableListOf<String>()
    }
    private val skipped = object : ThreadLocal<MutableList<Pair<String, String>>>() {
        override fun initialValue() = mutableListOf<Pair<String, String>>()
    }

    fun begin() {
        rendered.get().clear()
        skipped.get().clear()
    }

    fun type(t: String) {
        if (t.isNotBlank()) rendered.get().add(t)
    }

    fun skip(t: String, reason: String) {
        skipped.get().add(t to reason)
    }

    fun renderedTypes(): List<String> = rendered.get().toList()

    fun skippedJson(): org.json.JSONArray {
        val arr = org.json.JSONArray()
        for ((t, reason) in skipped.get()) {
            arr.put(org.json.JSONObject().put("type", t).put("reason", reason))
        }
        return arr
    }
}

/**
 * The generic picker entry (`@xml/tauri_widget_info`, any size). Kept for placements made
 * before the per-size entries and for `requestWidget`; its info is `hide_from_picker`.
 */
open class TauriGlanceWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = TauriGlanceWidget()

    /** An intent addressed to one entry is for that entry only (the per-size entries are
     *  subclasses with the same filters; a host that matches by filter would run each). */
    override fun onReceive(context: Context, intent: android.content.Intent) {
        val target = intent.component?.className
        if (target != null && target != javaClass.name) return
        super.onReceive(context, intent)
    }

    override fun onUpdate(context: Context, appWidgetManager: AppWidgetManager, appWidgetIds: IntArray) {
        super.onUpdate(context, appWidgetManager, appWidgetIds)
        LifecycleWake.wake(context, appWidgetIds)
    }

    override fun onAppWidgetOptionsChanged(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetId: Int,
        newOptions: android.os.Bundle,
    ) {
        super.onAppWidgetOptionsChanged(context, appWidgetManager, appWidgetId, newOptions)
        LifecycleWake.wake(context, intArrayOf(appWidgetId))
    }

    override fun onDeleted(context: Context, appWidgetIds: IntArray) {
        // The group goes with the binding: read it first.
        val groups = LifecycleWake.groupsOf(context, appWidgetIds)
        for (id in appWidgetIds) {
            WidgetStoreKeys.clearInstance(context, id)
        }
        super.onDeleted(context, appWidgetIds)
        LifecycleWake.send(groups)
    }

    /** Backup restore: the launcher gave the placements new ids; their bindings and state follow. */
    override fun onRestored(context: Context, oldWidgetIds: IntArray, newWidgetIds: IntArray) {
        WidgetStoreKeys.migrateIds(context, oldWidgetIds, newWidgetIds)
        super.onRestored(context, oldWidgetIds, newWidgetIds)
    }
}

/** Picker entries per size (2×2, 4×2, 4×4): the same widget with its own provider info,
 *  label and default cell size. The entry gives the first family; the size wins after. */
class TauriGlanceWidgetReceiverSmall : TauriGlanceWidgetReceiver()
class TauriGlanceWidgetReceiverMedium : TauriGlanceWidgetReceiver()
class TauriGlanceWidgetReceiverLarge : TauriGlanceWidgetReceiver()

/** The widget's receivers (picker entries): every placement of ours is bound to one. */
internal object WidgetReceivers {
    val ALL: List<Class<out TauriGlanceWidgetReceiver>> = listOf(
        TauriGlanceWidgetReceiver::class.java,
        TauriGlanceWidgetReceiverSmall::class.java,
        TauriGlanceWidgetReceiverMedium::class.java,
        TauriGlanceWidgetReceiverLarge::class.java,
    )
    private val PICKED = mapOf(
        TauriGlanceWidgetReceiverSmall::class.java.name to "small",
        TauriGlanceWidgetReceiverMedium::class.java.name to "medium",
        TauriGlanceWidgetReceiverLarge::class.java.name to "large",
    )

    /** Every placement, whichever entry it was added from. */
    fun ids(context: Context): IntArray {
        val awm = AppWidgetManager.getInstance(context)
        // Distinct: a host that ignores the component (Robolectric's) lists every id per entry.
        return ALL.flatMap { awm.getAppWidgetIds(android.content.ComponentName(context, it))?.asList().orEmpty() }
            .distinct().toIntArray()
    }

    /** The family of the per-size entry [appWidgetId] was added from; null for the generic one. */
    fun pickedFamily(context: Context, appWidgetId: Int): String? =
        AppWidgetManager.getInstance(context).getAppWidgetInfo(appWidgetId)?.provider?.className?.let(PICKED::get)
}

/**
 * Wakes a running app's `onWidgetLifecycle` (ADR 0008 §2). The receiver only says "look
 * again" (`widget-lifecycle-pending {group}`); Rust lists the placements and diffs them
 * against what the app acknowledged. Only a live plugin (a WebView that can hear it) is
 * woken: otherwise the next app start / resume finds the changes.
 */
internal object LifecycleWake {
    /** Where a wake goes: the live plugin's notifier, or null. Tests replace it. */
    @Volatile
    var target: () -> ((String) -> Unit)? = {
        WidgetBridgePlugin.pluginInstance?.takeIf { it.isAlive() }?.let { p -> { group: String -> p.notifyLifecycle(group) } }
    }

    fun groupsOf(context: Context, appWidgetIds: IntArray): List<String> =
        appWidgetIds.map { WidgetStoreKeys.resolveGroup(context, it) }.distinct()

    fun send(groups: List<String>) {
        val notify = target() ?: return
        groups.forEach(notify)
    }

    fun wake(context: Context, appWidgetIds: IntArray) = send(groupsOf(context, appWidgetIds))
}

/**
 * Placements on the home screen, as `getActiveWidgets` lists them: `placement` is the
 * `appWidgetId`, `instance` the Edit choice (else the id), `size` the family.
 */
/** The launcher's size options for [appWidgetId], for the log. */
internal fun optionSizes(context: Context, appWidgetId: Int): String {
    val o = AppWidgetManager.getInstance(context).getAppWidgetOptions(appWidgetId)
    @Suppress("DEPRECATION")
    val sizes = if (android.os.Build.VERSION.SDK_INT >= 31) o.getParcelableArrayList<android.util.SizeF>(AppWidgetManager.OPTION_APPWIDGET_SIZES) else null
    return "min=${o.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH)}x${o.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT)} " +
        "max=${o.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH)}x${o.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT)} sizes=$sizes"
}

/**
 * A placement's family from its options, for its portrait slot: min width × max height (MIN_WIDTH
 * is the portrait width, MIN_HEIGHT the short landscape height, so min × min is neither slot).
 */
internal fun placementFamily(o: android.os.Bundle, picked: String? = null): String =
    picked?.takeUnless { hasReportedSize(o) } ?: TauriGlanceWidget.familyFor(
        o.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 0).toFloat(),
        o.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 0).toFloat(),
        o.getInt(AppWidgetManager.OPTION_APPWIDGET_HOST_CATEGORY, AppWidgetProviderInfo.WIDGET_CATEGORY_HOME_SCREEN),
    )

/** The launcher reported a size (until then Glance composes the provider info's minimum). */
internal fun hasReportedSize(o: android.os.Bundle): Boolean {
    if (o.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 0) > 0) return true
    @Suppress("DEPRECATION")
    return android.os.Build.VERSION.SDK_INT >= 31 &&
        !o.getParcelableArrayList<android.util.SizeF>(AppWidgetManager.OPTION_APPWIDGET_SIZES).isNullOrEmpty()
}

/**
 * Family of the first draw: the per-size picker entry's while the launcher has reported no
 * size; null once it has (the size wins, so a resize changes the layout) or for the generic entry.
 */
internal fun pickedFirstFamily(context: Context, appWidgetId: Int): String? {
    if (appWidgetId < 0) return null
    val o = AppWidgetManager.getInstance(context).getAppWidgetOptions(appWidgetId)
    val keyguard = o.getInt(AppWidgetManager.OPTION_APPWIDGET_HOST_CATEGORY, 0) == AppWidgetProviderInfo.WIDGET_CATEGORY_KEYGUARD
    return if (keyguard || hasReportedSize(o)) null else WidgetReceivers.pickedFamily(context, appWidgetId)
}

internal fun activePlacements(context: Context): JSONArray {
    val awm = AppWidgetManager.getInstance(context)
    val ids = WidgetReceivers.ids(context)
    val arr = JSONArray()
    for (id in ids) {
        val size = placementFamily(awm.getAppWidgetOptions(id), WidgetReceivers.pickedFamily(context, id))
        arr.put(
            JSONObject()
                .put("widgetId", WidgetStoreKeys.resolveWidgetId(context, id))
                .put("instance", WidgetStoreKeys.placementInstance(context, id))
                .put("placement", id.toString())
                .put("size", size)
        )
    }
    return arr
}

/**
 * Preview shown in the launcher's "Add widget?" dialog for `requestWidget`: the stored config,
 * with none of `provideGlance`'s side effects (no binding, source fetch or alarms).
 */
internal class PinPreviewWidget : GlanceAppWidget() {
    override suspend fun provideGlance(context: Context, id: androidx.glance.GlanceId) {
        provideContent {
            val s = LocalSize.current
            WidgetPreview(context, TauriGlanceWidget.familyFor(s.width.value, s.height.value))
        }
    }
}

class TauriGlanceWidget : GlanceAppWidget() {
    override val stateDefinition = PreferencesGlanceStateDefinition

    // Exact: one composition per size the launcher reports (portrait and landscape), so the
    // family and the chrome bitmaps follow resizes instead of the size at first bind.
    override val sizeMode: SizeMode = SizeMode.Exact

    override suspend fun provideGlance(context: Context, id: androidx.glance.GlanceId) {
        val appWidgetId = appWidgetIdOf(context, id)
        val p = Placement.read(context, appWidgetId)
        val fetched = WidgetSource.enqueueIfDue(context, p.configRaw, p.group, p.widgetId, p.instance)
        Log.d(TAG, "provideGlance appWidgetId=$appWidgetId group=${p.group} widgetId=${p.widgetId} own=${p.ownConfig} prefCfgHash=${cfgHash(p.configRaw)}")
        // Only bind when this instance already has a mapping or a real config —
        // otherwise a fresh tile would permanently latch onto fallback "default".
        val alreadyMapped = WidgetStoreKeys.mappedWidgetId(context, appWidgetId) != null
        if (appWidgetId >= 0 && (alreadyMapped || (p.configRaw != null && !p.fromBundle))) {
            WidgetStoreKeys.bindInstance(context, appWidgetId, p.widgetId, p.group)
        }
        WidgetScheduler.scheduleFor(context, p.configRaw, fetched.second, p.instance)
        val hostCategory = hostCategory(context, appWidgetId)
        if (appWidgetId >= 0) Log.d(TAG, "options appWidgetId=$appWidgetId ${optionSizes(context, appWidgetId)}")
        provideContent {
            val s = LocalSize.current
            val family = pickedFirstFamily(context, appWidgetId) ?: familyFor(s.width.value, s.height.value, hostCategory)
            Log.d(TAG, "compose appWidgetId=$appWidgetId size=${s.width.value}x${s.height.value}dp family=$family")
            WidgetRoot(context = context, size = family, appWidgetId = appWidgetId)
        }
    }

    /**
     * A composition that throws (bad IR, Glance limits) shows the styled error layout instead
     * of the launcher's generic "Can't load widget", and leaves a receipt saying why.
     */
    override fun onCompositionError(
        context: Context,
        glanceId: androidx.glance.GlanceId,
        appWidgetId: Int,
        throwable: Throwable,
    ) {
        Log.e(TAG, "composition failed appWidgetId=$appWidgetId", throwable)
        runCatching { writeErrorReceipt(context, appWidgetId, throwable) }
        AppWidgetManager.getInstance(context).updateAppWidget(appWidgetId, errorViews(context))
    }

    /** Picker previews (Android 15+, `setWidgetPreviews`): the stored config, per size. */
    override val previewSizeMode = SizeMode.Responsive(PREVIEW_SIZES)

    override suspend fun providePreview(context: Context, widgetCategory: Int) {
        provideContent {
            val s = LocalSize.current
            WidgetPreview(context, familyFor(s.width.value, s.height.value))
        }
    }

    companion object {
        internal val PREVIEW_SIZES = setOf(DpSize(110.dp, 110.dp), DpSize(250.dp, 110.dp), DpSize(250.dp, 250.dp))

        internal fun errorViews(context: Context): RemoteViews {
            val rv = RemoteViews(context.packageName, R.layout.tauri_widget_error)
            context.packageManager.getLaunchIntentForPackage(context.packageName)?.let { launch ->
                rv.setOnClickPendingIntent(
                    R.id.tauri_widget_error_root,
                    PendingIntent.getActivity(context, 0, launch, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE),
                )
            }
            return rv
        }

        internal fun writeErrorReceipt(context: Context, appWidgetId: Int, throwable: Throwable) {
            val p = Placement.read(context, appWidgetId)
            WidgetReceipts.write(
                context,
                JSONObject()
                    .put("widgetId", p.widgetId)
                    .put("group", p.group)
                    .put("instance", p.instance ?: appWidgetId.toString())
                    .put("appWidgetId", appWidgetId)
                    .put("nonce", p.nonce)
                    .put("schema", 1)
                    .put("source", "prefs")
                    .put("trigger", "error")
                    .put("rendered", JSONArray())
                    .put("skipped", JSONArray().put(JSONObject().put("type", "widget").put("reason", "composition error: ${throwable.javaClass.simpleName}: ${throwable.message}")))
                    .put("error", "${throwable.javaClass.simpleName}: ${throwable.message}"),
            )
        }

        /** `OPTION_APPWIDGET_HOST_CATEGORY` of a placement (home screen when unknown). */
        internal fun hostCategory(context: Context, appWidgetId: Int): Int =
            if (appWidgetId < 0) AppWidgetProviderInfo.WIDGET_CATEGORY_HOME_SCREEN
            else runCatching {
                AppWidgetManager.getInstance(context).getAppWidgetOptions(appWidgetId)
                    .getInt(AppWidgetManager.OPTION_APPWIDGET_HOST_CATEGORY, AppWidgetProviderInfo.WIDGET_CATEGORY_HOME_SCREEN)
            }.getOrDefault(AppWidgetProviderInfo.WIDGET_CATEGORY_HOME_SCREEN)

        /**
         * Size family from the dp size being composed. A lock-screen host (keyguard: Galaxy
         * Flip cover screen, Android 16 lock-screen hub) gets `small`: it is seen at a glance,
         * often on a small display, however large the cell it reports.
         */
        fun familyFor(widthDp: Float, heightDp: Float, hostCategory: Int = AppWidgetProviderInfo.WIDGET_CATEGORY_HOME_SCREEN): String = when {
            hostCategory == AppWidgetProviderInfo.WIDGET_CATEGORY_KEYGUARD -> "small"
            // Large: a 4×4 slot, ~285 dp wide on a 5-column phone grid; tall, not a wide 4×2.
            widthDp >= 250 && heightDp >= 260 && heightDp >= widthDp * 0.75f -> "large"
            widthDp >= 180 && heightDp >= 110 -> "medium"
            else -> "small"
        }
    }
}

/**
 * Bundled default configs (ADR 0008 §1): `assets/tauri-widgets/initial.json` of the app,
 * `{"widgets": {"<widgetId>": WidgetConfig}}`. Drawn until the app stores a config.
 */
internal object BundledDefaults {
    const val ASSET = "tauri-widgets/initial.json"

    /** The file's bytes; null when the app ships none. */
    fun bytes(context: Context): ByteArray? =
        runCatching { context.assets.open(ASSET).use { it.readBytes() } }.getOrNull()

    /** Raw config JSON of [widgetId] in [bytes]; null when missing or not JSON. */
    fun rawConfig(bytes: ByteArray?, widgetId: String): String? = runCatching {
        JSONObject(String(bytes ?: return null, Charsets.UTF_8)).optJSONObject("widgets")?.optJSONObject(widgetId)?.toString()
    }.getOrNull()
}

/**
 * Picker preview fingerprint (ADR 0008 §6): Android allows about two `setWidgetPreviews`
 * per hour, so they are published only when the *shape* of the preview changes: a live
 * config rewritten every tick with new values keeps its fingerprint. Publishes are at
 * least [GAP_MS] apart; a change inside the gap is deferred to its end (coalesced).
 */
internal object PreviewFingerprint {
    /** Bump when the Glance drawing of a preview changes. */
    const val RENDERER_VERSION = 2
    const val KEY = "preview_fingerprint"
    const val ATTEMPT_KEY = "preview_attempt_ms"

    /** Half the system's ~2 per hour. */
    const val GAP_MS = 30 * 60_000L

    /**
     * Config shape: keys, element `type`s and arrays of objects kept; scalar values (text,
     * numbers, colors) and scalar arrays (chart points) collapsed. The `preview` layer is the
     * picker's own sample data, kept verbatim.
     */
    fun shape(config: String?): String? {
        val root = config?.let { runCatching { JSONObject(it) }.getOrNull() } ?: return config
        fun walk(v: Any?, key: String?): Any? = when {
            v is JSONObject -> JSONObject().also { o ->
                for (k in v.keys().asSequence().sorted()) o.put(k, if (key == null && k == "preview") v.opt(k) else walk(v.opt(k), k))
            }
            v is JSONArray && (0 until v.length()).any { v.opt(it) is JSONObject || v.opt(it) is JSONArray } ->
                JSONArray().also { a -> for (i in 0 until v.length()) a.put(walk(v.opt(i), key)) }
            v is JSONArray -> "[]"
            key == "type" -> v
            else -> 0
        }
        return walk(root, null).toString()
    }

    /** sha256 hex of config shape ‖ bundled default ‖ sizes ‖ renderer version. */
    fun of(config: String?, bundled: ByteArray?, sizes: Collection<DpSize>): String {
        val md = java.security.MessageDigest.getInstance("SHA-256")
        // Length-prefixed parts: moving bytes between parts changes the hash.
        fun part(b: ByteArray?) {
            md.update((b?.size ?: -1).toString().toByteArray()); md.update(0.toByte()); if (b != null) md.update(b)
        }
        part(shape(config)?.toByteArray(Charsets.UTF_8))
        part(bundled)
        part(sizes.joinToString(",") { "${it.width.value}x${it.height.value}" }.toByteArray())
        part("$RENDERER_VERSION/${Resolve.CONTRACT_VERSION}".toByteArray())
        return md.digest().joinToString("") { "%02x".format(it) }
    }

    /** Inputs of the preview the picker would show now (the active widget, see [WidgetPreview]). */
    fun current(context: Context): String {
        val bundled = BundledDefaults.bytes(context)
        return of(Placement.read(context, -1, bundled).configRaw, bundled, TauriGlanceWidget.PREVIEW_SIZES)
    }

    /**
     * Calls [publish] when the fingerprint differs from the last published one and the last
     * attempt is [GAP_MS] old; inside the gap it calls [defer] with the wait left (the caller
     * schedules one trailing attempt). A rate-limited publish counts as an attempt. Returns
     * whether it published.
     */
    fun publishIfChanged(
        context: Context,
        now: Long = System.currentTimeMillis(),
        defer: (Long) -> Unit = {},
        publish: () -> Boolean,
    ): Boolean {
        val fp = current(context)
        val meta = WidgetStoreKeys.metaPrefs(context)
        if (meta.getString(KEY, null) == fp) return false
        val last = meta.getLong(ATTEMPT_KEY, 0L)
        if (last > 0L && now - last < GAP_MS) {
            defer(GAP_MS - (now - last))
            return false
        }
        meta.edit().putLong(ATTEMPT_KEY, now).apply()
        if (!publish()) return false
        meta.edit().putString(KEY, fp).apply()
        return true
    }
}

/** Prefs-backed inputs of one placement; cheap SharedPreferences reads. */
internal class Placement(
    val group: String,
    val widgetId: String,
    val instance: String?,
    val ownConfig: Boolean,
    /** Read order: store → bundled default ([fromBundle]) → null (the built-in placeholder). */
    val configRaw: String?,
    val hostData: Any?,
    val nonce: Long,
    val fromBundle: Boolean = false,
) {
    val scopedId: String get() = WidgetStoreKeys.scopedId(widgetId, instance)

    companion object {
        fun read(context: Context, appWidgetId: Int, bundled: ByteArray? = null): Placement {
            val group = WidgetStoreKeys.resolveGroup(context, appWidgetId)
            val widgetId = WidgetStoreKeys.resolveWidgetId(context, appWidgetId)
            val prefs = context.getSharedPreferences(group, Context.MODE_PRIVATE)
            // Placement id = the instance picked in WidgetConfigActivity, else the appWidgetId
            // (`setWidgetConfig(…, instance = "<appWidgetId>")`).
            val instance = WidgetStoreKeys.placementInstance(context, appWidgetId)
            val stored = WidgetStoreKeys.lookupKeys(WidgetStoreKeys.CONFIG_PREFIX, widgetId, instance)
                .firstNotNullOfOrNull { prefs.getString(it, null) }
            val fromBundle = if (stored == null) BundledDefaults.rawConfig(bundled ?: BundledDefaults.bytes(context), widgetId) else null
            return Placement(
                group = group,
                widgetId = widgetId,
                instance = instance,
                ownConfig = instance != null &&
                    prefs.getString(WidgetStoreKeys.configKey(WidgetStoreKeys.scopedId(widgetId, instance)), null) != null,
                configRaw = stored ?: fromBundle,
                hostData = WidgetStoreKeys.lookupKeys(WidgetStoreKeys.DATA_PREFIX, widgetId, instance)
                    .firstNotNullOfOrNull { Resolve.json(prefs.getString(it, null)) },
                nonce = prefs.getString(WidgetStoreKeys.META_NONCE, "0")?.toLongOrNull() ?: 0L,
                fromBundle = stored == null && fromBundle != null,
            )
        }
    }
}

@Composable
internal fun WidgetRoot(context: Context, size: String, appWidgetId: Int = -1) {
    val state = currentState<Preferences>()
    val stateNonce = state[NONCE_STATE_KEY]
    // update()/updateAll() on a running Glance session only recomposes (provideGlance is not
    // re-run), so prefs are read here: every state nonce bump re-reads config and data.
    val p = Placement.read(context, appWidgetId)
    // A placement with its own config ignores the widget-wide config pushed into state.
    val stateConfig = if (p.ownConfig) null else state[CONFIG_STATE_KEY]
    val effectiveConfig = stateConfig ?: p.configRaw
    val source = if (stateConfig != null) "state" else if (p.fromBundle) "bundle" else "prefs"
    val cfgObj = Resolve.json(effectiveConfig) as? JSONObject
    val cfgData = cfgObj?.opt("data")
    val widgetState = WidgetStoreKeys.readState(
        context.getSharedPreferences(p.group, Context.MODE_PRIVATE), p.widgetId, p.instance, cfgObj?.opt("state"),
    )
    // Fetched source data comes from its cache (WidgetSourceWorker refreshes it when due).
    val fetched = WidgetSource.read(context, p.scopedId).data
    WidgetRootBody(
        context,
        effectiveConfig,
        size,
        source,
        stateNonce,
        appWidgetId = appWidgetId,
        group = p.group,
        widgetId = p.widgetId,
        nonce = p.nonce,
        instance = p.instance,
        data = Resolve.mergeData(listOf(cfgData, p.hostData, fetched)),
        state = widgetState,
    )
}

/**
 * Generated / pin-dialog preview: the active widget's stored config (else the bundled
 * default), data and state, with the config's `preview` layer on top (no placement).
 */
@Composable
internal fun WidgetPreview(context: Context, size: String, bundled: ByteArray? = null) {
    val p = Placement.read(context, -1, bundled)
    val cfg = Resolve.json(p.configRaw) as? JSONObject
    WidgetRootBody(
        context,
        p.configRaw,
        size,
        source = "preview",
        stateNonce = null,
        widgetId = p.widgetId,
        data = Resolve.mergeData(listOf(cfg?.opt("data"), p.hostData)),
        state = WidgetStoreKeys.readState(
            context.getSharedPreferences(p.group, Context.MODE_PRIVATE), p.widgetId, null, cfg?.opt("state"),
        ),
        isPreview = true,
    )
}

/** Headless / unit-test entry: no Glance Preferences state (avoids currentState). */
@Composable
internal fun WidgetRootDirect(context: Context, configRaw: String?, size: String) {
    WidgetRootBody(
        context,
        configRaw,
        size,
        source = "harness",
        stateNonce = null,
    )
}

@Composable
private fun WidgetRootBody(
    context: Context,
    effectiveConfig: String?,
    size: String,
    source: String,
    stateNonce: String?,
    appWidgetId: Int = -1,
    group: String = "",
    widgetId: String = "default",
    nonce: Long = 0L,
    instance: String? = null,
    data: Any? = null,
    state: Any? = null,
    isPreview: Boolean = false,
) {
    RenderTrace.begin()
    Log.d(
        TAG,
        "WidgetRoot source=$source size=$size cfgHash=${cfgHash(effectiveConfig)} nonce=${stateNonce ?: "null"} len=${effectiveConfig?.length ?: 0}"
    )

    if (effectiveConfig.isNullOrBlank()) {
        Log.w(TAG, "WidgetRoot no configuration")
        Box(
            modifier = GlanceModifier.fillMaxSize().padding(12.dp),
            contentAlignment = Alignment.Center
        ) { Text("No configuration") }
        return
    }
    val config = runCatching {
        val raw = JSONObject(effectiveConfig)
        // Harness / unplaced renders have no stored state: the config defaults still apply.
        val env = JSONObject().put("platform", "android").put("family", size)
        Resolve.resolve(raw, Resolve.Context(System.currentTimeMillis(), currentLocaleTag(context), instance, data, state ?: raw.opt("state"), env, isPreview))
    }.getOrNull()
    if (config == null) {
        Log.e(TAG, "WidgetRoot invalid JSON cfgHash=${cfgHash(effectiveConfig)}")
        Box(modifier = GlanceModifier.fillMaxSize().padding(12.dp), contentAlignment = Alignment.Center) {
            Text("Invalid config")
        }
        return
    }
    val element = layoutFor(config, size)
    if (element == null) {
        Log.e(TAG, "WidgetRoot no layout branch for size=$size cfgHash=${cfgHash(effectiveConfig)}")
        Box(modifier = GlanceModifier.fillMaxSize().padding(12.dp), contentAlignment = Alignment.Center) {
            Text("No layout")
        }
        return
    }
    clampFrames(element)
    WIDGET_SURFACE_DARK.set(inferSurfaceDark(context, element.opt("background")))
    // Adaptive {light,dark} backgrounds must keep null override so isDarkMode wins.
    if (element.opt("background") is JSONObject) {
        val bg = element.optJSONObject("background")
        if (bg != null && bg.has("light") && bg.has("dark")) {
            WIDGET_SURFACE_DARK.set(null)
        }
    }
    // fillMaxSize on Column often collapses later siblings in Glance RemoteViews —
    // host Box fills the frame; content column only stretches width.
    // Root without its own cornerRadius: the system widget radius like every Apple widget
    // (developer.android.com "Implement rounded corners"; Glance applies it on API 31+).
    val rootMod = if (element.has("cornerRadius")) GlanceModifier.fillMaxSize()
    else GlanceModifier.fillMaxSize().appWidgetBackground().cornerRadius(android.R.dimen.system_app_widget_background_radius)
    Box(modifier = rootMod) {
        val slot = LocalSize.current
        RenderElement(
            RenderScope(
                context, size, slotW = slot.width.value, slotH = slot.height.value,
                keyguard = TauriGlanceWidget.hostCategory(context, appWidgetId) == android.appwidget.AppWidgetProviderInfo.WIDGET_CATEGORY_KEYGUARD,
            ),
            El(element),
            GlanceModifier.fillMaxWidth().fillMaxHeight(),
        )
    }
    WIDGET_SURFACE_DARK.remove()

    if (appWidgetId >= 0 && group.isNotBlank()) {
        val mapNonce = nonce
        val receipt = JSONObject()
            .put("widgetId", widgetId)
            .put("group", group)
            .put("instance", instance ?: appWidgetId.toString())
            .put("appWidgetId", appWidgetId)
            .put("nonce", mapNonce)
            .put("size", size)
            .put("schema", 1)
            .put("source", source)
            .put("trigger", "timeline")
            .put("rendered", JSONArray(RenderTrace.renderedTypes()))
            .put("skipped", RenderTrace.skippedJson())
            .put("ts", System.currentTimeMillis())
        WidgetReceipts.write(context, receipt)
    }
}


/** Device locale as BCP-47 (`pt-BR`). */
/**
 * The layout drawn for [size] (`tests/fixtures/sizes/`). Glance has no extra-large sizes
 * ([TauriGlanceWidget.familyFor] never returns them): `extraLarge` / `extraLargePortrait` are
 * drawn only when the config has no other layout; their branches keep the shared contract
 * (fall back to `large`).
 */
internal fun layoutFor(config: JSONObject, size: String): JSONObject? {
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

internal fun currentLocaleTag(context: Context): String {
    val conf = context.resources.configuration
    val loc = conf.locales[0]
    return loc?.toLanguageTag() ?: ""
}

/** Launcher id of a Glance id via the public API (`AppWidgetId` is library-restricted); -1 if none. */
internal fun appWidgetIdOf(context: Context, id: androidx.glance.GlanceId): Int =
    runCatching { GlanceAppWidgetManager(context).getAppWidgetId(id) }.getOrDefault(-1)
