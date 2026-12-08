package git.s00d.widgets

import android.graphics.Bitmap
import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.WearWire
import git.s00d.widgets.wear.WireJson
import io.kotest.property.Arb
import io.kotest.property.PropTestConfig
import io.kotest.property.arbitrary.boolean
import io.kotest.property.arbitrary.int
import io.kotest.property.arbitrary.list
import io.kotest.property.checkAll
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.ByteArrayOutputStream

/** Random taps, deliveries, resets and reinstalls against the outbox rules (ADR 0014 §10.2). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class ModelWearOutbox {
    private val groups = listOf("group.m.a", "group.m.b", "group.m.c")
    private val watches = listOf("w1", "w2")

    private fun tapsIn(queue: List<JSONObject>): List<String> =
        queue.mapNotNull { WireJson.obj(it.optString("payload"))?.opt("action") as? String }

    /**
     * Given any sequence of taps on two watches and three groups mixed with lost, duplicated and
     * offline deliveries (and, in half the runs, phone store resets and watch reinstalls), when
     * the link heals, then: no tap is ever applied twice; without resets every tap is applied
     * exactly once and nothing is dropped; with them every tap is applied or counted dropped
     * (or lost with its install); an outbox never exceeds its cap or byte budget.
     */
    @Test
    fun outboxRules() = runBlocking<Unit> {
        checkAll(PropTestConfig(iterations = 40), Arb.list(Arb.int(0, 99), 1..40), Arb.boolean()) { ops, resets ->
            val rig = WearRig(*watches.toTypedArray())
            groups.forEach { rig.write(it, "config:w" to """{"version":1,"state":{"n":0}}""") }
            rig.settle()
            val archive = mutableListOf<String>()
            var issued = 0
            var lost = 0
            for (op in ops) {
                val w = watches[op % 2]
                val g = groups[(op / 2) % 3]
                when (op % 10) {
                    0, 1, 2, 3 -> { rig.tap(w, Placement(g, "w", null), JSONObject().put("action", "t${issued++}")); rig.execs.getValue(w).drain() }
                    4 -> rig.net.dropNext("data")
                    5 -> rig.net.dropNext("request")
                    6 -> rig.net.duplicateNext("data")
                    7 -> if (rig.net.isOnline(w)) rig.net.disconnect(w) else rig.net.connect(w)
                    8 -> if (resets) {
                        archive += tapsIn(rig.pending(g))
                        rig.prefs("phone", g).edit().clear().commit()
                        rig.write(g, "config:w" to """{"version":1,"state":{"n":0}}""")
                    }
                    9 -> if (resets) {
                        // The install's unsent taps and its dropped count go with it.
                        lost += groups.sumOf { g2 ->
                            WearWire.outbox(rig.store(w, g2))?.let { it.getJSONArray("envelopes").length() + it.getInt("dropped") } ?: 0
                        }
                        groups.forEach { rig.prefs(w, it).edit().clear().commit() }
                        rig.meta(w).edit().clear().commit()
                        rig.blobDir(w).deleteRecursively()
                        rig.newWatch(w)
                        rig.watch(w).start()
                    }
                }
                rig.net.deliver(); rig.phoneExec.drain()
                for (x in watches) for (gg in groups) {
                    val box = WearWire.outbox(rig.store(x, gg)) ?: continue
                    assertTrue(box.getJSONArray("envelopes").length() <= WearWire.OUTBOX_CAP)
                    assertTrue(WireJson.text(WearWire.outboxContext(mapOf(gg to rig.store(x, gg)))).toByteArray().size <= WearWire.OUTBOX_BUDGET)
                }
            }
            // A drop still armed would hit the heal's own context event (seed -4467810633342717963).
            rig.net.calm()
            watches.forEach { rig.net.connect(it) }
            rig.settle()
            watches.forEach { rig.watch(it).start() }
            rig.phone.start()
            rig.settle()
            val applied = archive + groups.flatMap { tapsIn(rig.pending(it)) }
            val counts = applied.groupingBy { it }.eachCount()
            assertTrue("applied twice: ${counts.filterValues { it > 1 }} ops=$ops", counts.values.all { it == 1 })
            val dropped = watches.sumOf { rig.watch(it).status().getInt("dropped") }
            val pending = watches.sumOf { rig.watch(it).status().getInt("pending") }
            assertEquals("pending after heal, ops=$ops", 0, pending)
            if (!resets) {
                assertEquals("ops=$ops", issued, applied.size)
                assertEquals(0, dropped)
            } else {
                assertTrue("issued=$issued applied=${applied.size} dropped=$dropped lost=$lost ops=$ops", issued - lost <= applied.size + dropped)
            }
        }
    }
}

/** Random image and response changes with partial deliveries against the blob cache (ADR 0014 §7). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ModelWearBlobs {
    private val g = "group.m.a"

    private fun png(seed: Int): ByteArray {
        val bmp = Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888)
        bmp.eraseColor(0x7F000000 or (seed * 7919 and 0xFFFFFF))
        return ByteArrayOutputStream().also { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /** Given any sequence of image / response changes and lost deliveries, when the link heals, then the watch holds every blob the context references (unused ones only as cache), within its budget. */
    @Test
    fun cacheMatchesReferences() = runBlocking<Unit> {
        checkAll(PropTestConfig(iterations = 25), Arb.list(Arb.int(0, 59), 1..25)) { ops ->
            val rig = WearRig("w1")
            rig.budget["w1"] = 2_000L
            rig.newWatch("w1")
            val config = """{"version":1,"small":{"type":"vstack","children":[{"type":"image","asset":"a"},{"type":"image","asset":"b"},{"type":"image","url":"https://x/c.png"}]},"source":{"url":"https://api.example.com/w"}}"""
            listOf("image:asset:a", "image:asset:b", "image:url:https://x/c.png").forEachIndexed { i, r -> rig.sourceBytes["$r|$g"] = png(i) }
            rig.write(g, "config:w" to config)
            for (op in ops) {
                when (op % 6) {
                    0, 1, 2 -> rig.sourceBytes[listOf("image:asset:a", "image:asset:b", "image:url:https://x/c.png")[op % 3] + "|$g"] = png(op)
                    3 -> {
                        rig.sourceBytes["fetched:w|$g"] = """{"v":$op}""".toByteArray()
                        rig.sources[g] = mutableMapOf("w" to SourceFetch.Cached(JSONObject("""{"v":$op}"""), op.toLong() + 1, null))
                    }
                    4 -> rig.net.dropNext("data")
                    5 -> rig.sourceBytes.remove("image:asset:b|$g")
                }
                rig.phone.mirror()
                rig.net.deliver(); rig.phoneExec.drain(); rig.execs.getValue("w1").drain()
            }
            rig.net.calm()
            rig.settle()
            rig.watch().start(); rig.settle()
            val referenced = WearWire.storedExtras(rig.store("w1", g)).blobs.values.toSet()
            val held = rig.blobDir("w1").list()!!.filter { it.length == 64 }.toSet()
            val total = rig.blobDir("w1").listFiles()!!.sumOf { it.length() }
            // The images and responses are a few hundred bytes together: all fit the budget.
            assertTrue("ops=$ops held=$held referenced=$referenced", held.containsAll(referenced))
            assertTrue("bytes $total ops=$ops", total <= 2_000L)
            assertEquals("phone items match references", referenced,
                rig.net.items("phone").filter { it.path.startsWith(WearWire.PATH_BLOB) }.map { it.path.removePrefix(WearWire.PATH_BLOB) }.toSet())
        }
    }
}
