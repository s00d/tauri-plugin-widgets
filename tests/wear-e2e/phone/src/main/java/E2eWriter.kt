package git.s00d.widgets.e2e

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.util.Log
import git.s00d.widgets.ImageStore
import git.s00d.widgets.Secrets
import git.s00d.widgets.SourceFetch
import git.s00d.widgets.WidgetCodec
import git.s00d.widgets.WidgetStoreKeys
import git.s00d.widgets.putText
import git.s00d.widgets.wear.ActivityMirror
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.File

/**
 * Writes the phone stores the way the plugin does, for scripts/sh/wear-e2e.sh:
 * `am broadcast -n git.s00d.widgets.e2e/.E2eWriter --es op <op> …`. Every op logs
 * `e2e done op=<op> …` (tag TauriWearE2e) when written; the script waits for that line. Every
 * `json` extra is base64 of the JSON text.
 *
 * - `write --es group G --es json '{"key":"value"|null}'`: group keys (null deletes), one locked write.
 * - `image --es group G --es key K --es color rrggbb`: an image-store PNG, then the group's stamp.
 * - `urlimage --es group G --es url U --es color rrggbb`: the plugin's url download cache entry.
 * - `fetched --es id SCOPED --es json TEXT`: the `source` response cache entry.
 * - `secret --es group G --es name N --es value V`, `hosts --es json '["h"]'`, `watchsecrets --ez on B`.
 * - `activity --es id I --es group G --es json CONTENT`, `endactivity --es id I`.
 */
class E2eWriter : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val ctx = context.applicationContext
        val op = intent.getStringExtra("op") ?: return
        val group = intent.getStringExtra("group")
        val detail = runCatching {
            when (op) {
                "write" -> {
                    val kv = JSONObject(json(intent)!!)
                    val wrote = WidgetStoreKeys.updateLocked(WidgetStoreKeys.prefs(ctx, group!!)) { m ->
                        for (k in kv.keys()) m.putText(k, if (kv.isNull(k)) null else kv.getString(k))
                        true
                    }
                    "group=$group wrote=$wrote"
                }
                "image" -> {
                    val f = File(ImageStore.dir(ctx), intent.getStringExtra("key")!!.lowercase())
                    f.parentFile!!.mkdirs()
                    f.writeBytes(png(intent.getStringExtra("color")!!))
                    touch(ctx, group!!)
                    "group=$group bytes=${f.length()}"
                }
                "urlimage" -> {
                    val f = ImageStore.urlFile(ctx, intent.getStringExtra("url")!!)!!
                    f.parentFile!!.mkdirs()
                    f.writeBytes(png(intent.getStringExtra("color")!!))
                    touch(ctx, group!!)
                    "group=$group bytes=${f.length()}"
                }
                "fetched" -> {
                    SourceFetch.write(ctx, intent.getStringExtra("id")!!, json(intent)!!, System.currentTimeMillis())
                    "id=${intent.getStringExtra("id")}"
                }
                "secret" -> {
                    Secrets.put(ctx, group!!, intent.getStringExtra("name")!!, intent.getStringExtra("value")!!)
                    "group=$group"
                }
                "hosts" -> {
                    val a = JSONArray(json(intent)!!)
                    Secrets.setHosts(ctx, (0 until a.length()).map { a.getString(it) })
                    "hosts=${a.length()}"
                }
                "watchsecrets" -> {
                    Secrets.setWatchEnabled(ctx, intent.getBooleanExtra("on", false))
                    "on=${Secrets.watchEnabled(ctx)}"
                }
                "activity" -> {
                    val id = intent.getStringExtra("id")!!
                    ctx.getSharedPreferences(ActivityMirror.PREFS, Context.MODE_PRIVATE).edit()
                        .putString("active:$id", group).putString("content:$id", WidgetCodec.envelope(json(intent)!!))
                        .putLong("ts:$id", System.currentTimeMillis()).commit()
                    "id=$id"
                }
                "endactivity" -> {
                    val id = intent.getStringExtra("id")!!
                    ctx.getSharedPreferences(ActivityMirror.PREFS, Context.MODE_PRIVATE).edit()
                        .remove("active:$id").remove("content:$id").remove("ts:$id").commit()
                    "id=$id"
                }
                else -> error("unknown op")
            }
        }.getOrElse { "failed: ${it.javaClass.simpleName} ${it.message}" }
        Log.i(TAG, "e2e done op=$op $detail")
    }

    /** `--es json` is base64 (UTF-8): the script passes JSON through `adb shell` without quoting. */
    private fun json(intent: Intent): String? =
        intent.getStringExtra("json")?.let { String(android.util.Base64.decode(it, android.util.Base64.DEFAULT), Charsets.UTF_8) }

    /** An image file changes no prefs: bump the group's stamp, as a store write after it would. */
    private fun touch(ctx: Context, group: String) {
        WidgetStoreKeys.updateLocked(WidgetStoreKeys.prefs(ctx, group)) { true }
    }

    private fun png(color: String): ByteArray {
        val bmp = Bitmap.createBitmap(64, 64, Bitmap.Config.ARGB_8888)
        Canvas(bmp).drawColor(Color.parseColor("#$color"))
        return ByteArrayOutputStream().also { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    companion object {
        const val TAG = "TauriWearE2e"
    }
}
