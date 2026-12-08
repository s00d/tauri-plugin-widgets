package git.s00d.widgets.wear

import android.content.Context
import android.content.SharedPreferences
import android.graphics.Bitmap
import android.graphics.Canvas
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.GoogleApiAvailability
import git.s00d.widgets.ActivityNotifications
import git.s00d.widgets.ImageStore
import git.s00d.widgets.Secrets
import git.s00d.widgets.SourceFetch
import git.s00d.widgets.WidgetStoreKeys
import java.io.ByteArrayOutputStream
import java.util.Locale
import java.util.concurrent.Executor
import java.util.concurrent.Executors

/**
 * The phone's one [PhoneMirror] (ADR 0014 §2): built over the app's stores and the Data Layer
 * when the process starts ([WearPhoneInitializer]), fed by prefs listeners on every registered
 * group, the registry, the source cache, the secrets and the activities, and by
 * [TauriWearPhoneService]. Sets [WearHooks.status] for `getWatchStatus`.
 */
object PhoneRuntime {
    private class Running(val mirror: PhoneMirror, val listeners: Listeners)

    @Volatile private var running: Running? = null

    /** The running mirror; started over [GmsWearLink] on first use. Null without Google Play
     *  services (no Data Layer: nothing to mirror to). */
    @Synchronized
    fun get(context: Context): PhoneMirror? {
        running?.let { return it.mirror }
        val ctx = context.applicationContext
        val gms = GoogleApiAvailability.getInstance().isGooglePlayServicesAvailable(ctx)
        if (gms != ConnectionResult.SUCCESS) {
            android.util.Log.i(PhoneMirror.TAG, "no Google Play services ($gms): Wear OS mirror off")
            return null
        }
        return start(ctx, GmsWearLink(ctx), Executors.newSingleThreadExecutor { r -> Thread(r, "tauri-wear-phone") })
    }

    /** Starts the mirror over [link] (the real one, or a fake in tests), replacing any running one. */
    @Synchronized
    fun start(
        context: Context,
        link: WearLink,
        executor: Executor,
        log: (String) -> Unit = { android.util.Log.i(PhoneMirror.TAG, it) },
    ): PhoneMirror {
        stop()
        val ctx = context.applicationContext
        val mirror = PhoneMirror(
            link,
            { g -> WidgetStoreKeys.prefs(ctx, g) },
            { WidgetStoreKeys.groups(ctx) },
            { _ -> SourceFetch.scopedIds(ctx).associateWith { SourceFetch.read(ctx, it) } },
            PhoneBlobs { ref, _ -> blobSource(ctx, ref) },
            StoreSecrets(ctx),
            {
                ActivityMirror.snapshot(ctx.getSharedPreferences(ActivityMirror.PREFS, Context.MODE_PRIVATE)) {
                    ActivityNotifications.isActive(ctx, it)
                }
            },
            executor,
            log = log,
        )
        running = Running(mirror, Listeners(ctx) { mirror.mirror() })
        WearHooks.status = mirror::status
        mirror.start()
        return mirror
    }

    /** Unregisters the listeners and the status hook (tests; the process end does it otherwise). */
    @Synchronized
    fun stop() {
        val r = running ?: return
        running = null
        r.listeners.stop()
        if (WearHooks.status != null) WearHooks.status = null
    }

    /**
     * Source bytes of a blob ref, read like the phone's widgets do: `image:asset:` a bundled
     * drawable, else the image store; `image:url:` the plugin's download cache; `fetched:` the
     * cached response text.
     */
    internal fun blobSource(ctx: Context, ref: String): ByteArray? = when {
        ref.startsWith(Blobs.IMAGE_ASSET) -> ref.removePrefix(Blobs.IMAGE_ASSET).let { key ->
            drawableBytes(ctx, key) ?: ImageStore.file(ctx, key)?.readBytes()
        }
        ref.startsWith(Blobs.IMAGE_URL) ->
            ImageStore.urlFile(ctx, ref.removePrefix(Blobs.IMAGE_URL))?.takeIf { it.isFile && it.length() > 0 }?.readBytes()
        ref.startsWith(Blobs.FETCHED) -> SourceFetch.raw(ctx, ref.removePrefix(Blobs.FETCHED))?.toByteArray()
        else -> null
    }

    @android.annotation.SuppressLint("DiscouragedApi") // name lookup: the drawable lives in the app
    private fun drawableBytes(ctx: Context, asset: String): ByteArray? {
        val name = asset.trim().lowercase(Locale.US).replace('-', '_')
        if (name.isEmpty()) return null
        val id = ctx.resources.getIdentifier(name, "drawable", ctx.packageName).takeIf { it != 0 } ?: return null
        val d = runCatching { ctx.getDrawable(id) }.getOrNull() ?: return null
        val w = d.intrinsicWidth.takeIf { it > 0 } ?: 256
        val h = d.intrinsicHeight.takeIf { it > 0 } ?: 256
        val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        d.setBounds(0, 0, w, h)
        d.draw(Canvas(bmp))
        return ByteArrayOutputStream().also { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    private class StoreSecrets(private val ctx: Context) : SecretsSource {
        override fun enabled() = Secrets.watchEnabled(ctx)
        override fun hosts() = Secrets.hosts(ctx)
        override fun get(group: String, name: String) = Secrets.get(ctx, group, name)
        override fun rev(group: String) = Secrets.rev(ctx, group)
    }

    /**
     * Prefs listeners (called on the main thread) on each registered group, the source cache,
     * the secrets and the activities; a registry change adds the new groups and mirrors. Prefs
     * hold listeners weakly: this object holds the one listener.
     */
    private class Listeners(private val ctx: Context, private val changed: () -> Unit) {
        private val listener = SharedPreferences.OnSharedPreferenceChangeListener { _, _ -> changed() }
        private val watched = HashMap<String, SharedPreferences>()
        private val unregisterGroups: () -> Unit

        init {
            listOf(WidgetStoreKeys.FETCHED_PREFS, Secrets.PREFS, ActivityMirror.PREFS).forEach(::watch)
            WidgetStoreKeys.groups(ctx).forEach(::watch)
            unregisterGroups = WidgetStoreKeys.onGroupsChanged(ctx) {
                WidgetStoreKeys.groups(ctx).forEach(::watch)
                changed()
            }
        }

        @Synchronized
        private fun watch(name: String) {
            if (name in watched) return
            val p = ctx.getSharedPreferences(name, Context.MODE_PRIVATE)
            p.registerOnSharedPreferenceChangeListener(listener)
            watched[name] = p
        }

        @Synchronized
        fun stop() {
            unregisterGroups()
            watched.values.forEach { it.unregisterOnSharedPreferenceChangeListener(listener) }
            watched.clear()
        }
    }
}

/** androidx.startup: the mirror starts with the app process (also when GMS starts it for an event). */
class WearPhoneInitializer : androidx.startup.Initializer<Unit> {
    override fun create(context: Context) {
        PhoneRuntime.get(context)
    }

    override fun dependencies(): List<Class<out androidx.startup.Initializer<*>>> = emptyList()
}
