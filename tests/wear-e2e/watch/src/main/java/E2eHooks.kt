package git.s00d.widgets.e2e

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import git.s00d.widgets.wear.GmsWearLink
import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.WearWire
import git.s00d.widgets.wear.WireJson
import git.s00d.widgets.wear.WatchRuntime
import org.json.JSONObject

/**
 * What scripts/sh/wear-e2e.sh asks of the watch: `am broadcast -n git.s00d.widgets.e2e/.E2eHooks
 * --es op <op> …`; every op logs `e2e done op=<op> …` (tag TauriWearE2e).
 *
 * - `start`: `WatchMirror.start()` (as a process start does), then its status.
 * - `status`: `WatchMirror.status()`.
 * - `tap --es placement KEY --es json TAP`: (TAP in base64) a tap on that placement, as a tile or the app makes it.
 * - `activitytap --es group G --es id I --es action A`: a mirrored activity's action button.
 * - `flush`: send the outbox again (the same item content: the duplicate scenario).
 * - `select --es surface tile|complication --ei id N --es placement KEY`: a picker choice.
 * - `items [--es path P]`: the Data Layer items the watch sees (path, size, groups).
 */
class E2eHooks : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val op = intent.getStringExtra("op") ?: return
        val pending = goAsync()
        Thread {
            val detail = runCatching {
                val rt = WatchRuntime.get(context) ?: error("no runtime (Google Play services)")
                when (op) {
                    "start" -> {
                        rt.mirror.start().get()
                        rt.mirror.status().toString()
                    }
                    "status" -> rt.mirror.status().toString()
                    "tap" -> {
                        val p = Placement.parse(intent.getStringExtra("placement")!!) ?: error("bad placement")
                        rt.mirror.tap(p, JSONObject(json(intent)!!)).get()
                        "placement=${p.key()}"
                    }
                    "flush" -> {
                        rt.mirror.flush().get()
                        "flushed"
                    }
                    "select" -> {
                        val p = intent.getStringExtra("placement")?.let(Placement::parse)
                        rt.mirror.select(intent.getStringExtra("surface")!!, intent.getIntExtra("id", 0), p)
                        "selected=${p?.key()}"
                    }
                    "activitytap" -> {
                        rt.mirror.activityTap(intent.getStringExtra("group")!!, intent.getStringExtra("id")!!, intent.getStringExtra("action")!!).get()
                        "id=${intent.getStringExtra("id")}"
                    }
                    "items" -> GmsWearLink(context).items(intent.getStringExtra("path") ?: "/").joinToString(" ") { i ->
                        "${i.node}${i.path}:${i.bytes?.size ?: "asset"}:groups=${i.bytes?.let { b -> WireJson.obj(String(b))?.let(WearWire::groupsOf) }}"
                    }
                    else -> error("unknown op")
                }
            }.getOrElse { "failed: ${it.javaClass.simpleName} ${it.message}" }
            Log.i(TAG, "e2e done op=$op $detail")
            pending.finish()
        }.start()
    }

    /** `--es json` is base64 (UTF-8): the script passes JSON through `adb shell` without quoting. */
    private fun json(intent: Intent): String? =
        intent.getStringExtra("json")?.let { String(android.util.Base64.decode(it, android.util.Base64.DEFAULT), Charsets.UTF_8) }

    companion object {
        const val TAG = "TauriWearE2e"
    }
}
