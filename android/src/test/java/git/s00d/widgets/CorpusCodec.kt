package git.s00d.widgets

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import git.s00d.widgets.wear.Placements
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

/**
 * Shared codec corpus `tests/fixtures/codec/` (ADR 0015; Rust `corpus_codec`, Swift and C#
 * `CorpusCodec`): Kotlin reads every vector as listed, writes envelopes Rust reads
 * (`by-kotlin.json`), reads 0.8.0 and mixed stores, and decodes only what a reader asks for.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [24, 35])
class CorpusCodec {
    private val fixtures = File(System.getProperty("fixtures.root")!!)
    private val dir = File(fixtures, "codec")
    private val repo = fixtures.parentFile!!.parentFile!!
    private fun json(name: String) = JSONObject(File(dir, name).readText())
    private fun cases() = json("vectors.json").getJSONArray("cases").let { a -> (0 until a.length()).map { a.getJSONObject(it) } }

    /** The text a case reads as: `text`, else `repeat.s` × `repeat.n`. */
    private fun text(c: JSONObject): String? =
        c.optString("text", null) ?: c.optJSONObject("repeat")?.let { r -> r.getString("s").repeat(r.getInt("n")) }

    private fun outcome(u: WidgetCodec.Unpacked): Pair<String, String?> = when (u) {
        is WidgetCodec.Unpacked.Plain -> "plain" to u.text
        is WidgetCodec.Unpacked.Inflated -> "inflated" to u.text
        is WidgetCodec.Unpacked.Broken -> "error" to null
    }

    /** Given `vectors.json`, when each stored value is read under the store cap and the activity cap, then it is plain, inflated or an error as listed, with the listed text. */
    @Test
    fun vectorsDecodeAsListed() {
        val limits = json("vectors.json").getJSONObject("limits")
        assertEquals(WireLimits.MAX_STORED_VALUE_BYTES, limits.getInt("maxStoredValueBytes"))
        assertEquals(WireLimits.MAX_INFLATED_BYTES, limits.getInt("maxInflatedBytes"))
        for (c in cases()) {
            val name = c.getString("name")
            val stored = c.getString("stored")
            for ((field, max) in listOf("store" to WireLimits.MAX_STORED_VALUE_BYTES, "activity" to WireLimits.MAX_INFLATED_BYTES)) {
                val (kind, got) = outcome(WidgetCodec.unpack(stored, max))
                assertEquals("$name ($field)", c.getString(field), kind)
                if (kind != "error") assertEquals("$name ($field)", text(c), got)
            }
            if (c.getString("store") == "error") {
                assertThrows(name, WidgetCodec.BrokenValue::class.java) { WidgetCodec.text(stored) }
                assertNull(name, WidgetCodec.readable(stored))
            }
        }
        // Trailing text after the object: not an envelope (every port's parser refuses it).
        val trailing = "{\"n\":2,\"z\":\"q64FAA==\"} x"
        assertEquals(trailing, WidgetCodec.text(trailing))
    }

    /** Given every written plain of the vectors, when Kotlin packs it, then it reads back, an over-cap value is refused, and `by-kotlin.json` (Rust reads it) holds the envelopes: written when missing or with `UPDATE_SNAPSHOTS`, else compared. */
    @Test
    fun writesEnvelopesRustReads() {
        val out = JSONObject()
        for (c in cases()) {
            val plain = c.optString("plain", null) ?: (if (c.has("repeat")) text(c) else null) ?: continue
            val name = c.getString("name")
            if (c.getString("store") == "error") {
                assertThrows(name, IllegalArgumentException::class.java) { WidgetCodec.pack(plain) }
                continue
            }
            val stored = WidgetCodec.pack(plain)
            assertTrue(name, stored.startsWith("{\"n\":${plain.toByteArray().size},\"z\":\""))
            assertEquals(name, WidgetCodec.Unpacked.Inflated(plain), WidgetCodec.unpack(stored))
            out.put(name, stored)
        }
        val file = File(dir, "by-kotlin.json")
        if (System.getenv("UPDATE_SNAPSHOTS") != null || !file.exists()) {
            val sorted = JSONObject()
            out.keys().asSequence().sorted().forEach { sorted.put(it, out.getString(it)) }
            file.writeText(sorted.toString(2) + "\n")
        }
        val written = JSONObject(file.readText())
        assertEquals(out.keys().asSequence().toSet(), written.keys().asSequence().toSet())
        for (k in out.keys()) assertEquals(k, out.getString(k), written.getString(k))
    }

    /** Given the three example configs as Rust stored them (`example-stored.json`), when Kotlin reads them, then each is the resolve fixture's config. */
    @Test
    fun exampleConfigsReadBack() {
        val stored = json("example-stored.json")
        for (name in listOf("crypto", "analog-clock", "weather")) {
            val want = JSONObject(File(fixtures, "resolve/example-$name.json").readText()).getJSONObject("config")
            assertEquals(name, canon(want), canon(JSONObject(WidgetCodec.text(stored.getString(name)))))
        }
    }

    /** Given a 0.8.0 store (the JSON file, with a BOM too, and the Android `prefs.xml` itself) and a rollout store (plain and envelopes side by side, one broken), when read, then every value is what `expected.json` lists and the broken one is unreadable, never its raw text. */
    @Test
    fun legacyAndMixedStoresRead() {
        fun check(file: String, map: Map<String, String>, expected: JSONObject) {
            assertEquals(file, expected.keys().asSequence().toSet(), map.keys)
            for (k in expected.keys()) {
                val w = expected.getJSONObject(k)
                if (w.has("text")) {
                    assertEquals("$file: $k", w.getString("text"), WidgetCodec.text(map.getValue(k)))
                    assertEquals("$file: $k", w.getString("text"), map.text(k))
                } else {
                    assertThrows("$file: $k", WidgetCodec.BrokenValue::class.java) { WidgetCodec.text(map.getValue(k)) }
                    assertNull("$file: $k", map.text(k))
                }
            }
        }
        for ((file, expected) in listOf(
            "legacy-0.8.0/widget_data.json" to "legacy-0.8.0/expected.json",
            "legacy-0.8.0/widget_data.bom.json" to "legacy-0.8.0/expected.json",
            "mixed/widget_data.json" to "mixed/expected.json",
        )) {
            val o = JSONObject(File(dir, file).readText().removePrefix("﻿"))
            check(file, o.keys().asSequence().associateWith { o.getString(it) }, json(expected))
        }
        // The 0.8.0 prefs file as Android wrote it, loaded by SharedPreferences.
        val ctx = ApplicationProvider.getApplicationContext<Context>()
        val xml = File(ctx.applicationInfo.dataDir, "shared_prefs/group.legacy.xml")
        xml.parentFile!!.mkdirs()
        File(dir, "legacy-0.8.0/prefs.xml").copyTo(xml, overwrite = true)
        val prefs = ctx.getSharedPreferences("group.legacy", Context.MODE_PRIVATE)
        check("prefs.xml", prefs.all.mapValues { it.value as String }, json("legacy-0.8.0/expected.json"))
        val expected = json("legacy-0.8.0/expected.json")
        for (k in expected.keys()) assertEquals(k, expected.getJSONObject(k).getString("text"), WidgetStoreKeys.read(prefs, k))
    }

    /** Given a store of many widgets written as envelopes, when one placement is drawn, then only its own values are decoded (config and data), not the whole store. */
    @Test
    fun readersDecodeOnlyWhatTheyRead() {
        val map = HashMap<String, String>()
        for (w in listOf("a", "b", "c")) {
            map.putText("config:$w", """{"version":1,"small":{"type":"text","content":"{{data.v}}"}}""")
            map.putText("data:$w", """{"v":"$w"}""")
        }
        val before = WidgetCodec.inflations
        val config = Placements.configText(map, "a", null)
        val data = map.text("data:a")
        assertEquals(2, WidgetCodec.inflations - before)
        assertTrue(config!!.contains("{{data.v}}"))
        assertEquals("""{"v":"a"}""", data)
        // A broken envelope is unreadable, not its raw text.
        map["config:b"] = """{"n":3,"z":"q64FAA=="}"""
        assertNull(Placements.configText(map, "b", null))
    }

    /** Given the plugin's sources, then every group-prefs value is read and written through [WidgetStoreKeys.read]/[WidgetStoreKeys.put] or [WidgetCodec] (no raw store value reaches a renderer), and no config travels in an Intent or WorkManager `Data` (Binder 1 MB, `Data` 10240 bytes): only keys and ids do. */
    @Test
    fun everyStoreValueGoesThroughTheCodec() {
        val roots = listOf("android/src/main", "android/core/src/main", "android/wear/src/main", "android/wear-phone/src/main")
            .map { File(repo, it) }.filter { it.isDirectory }
        val raw = Regex("""\.(getString|putString)\((WidgetStoreKeys\.(configKey|PENDING_ACTIONS|META_NONCE|META_UPDATED_AT|INSTANCES_PREFIX)|"(config|data|state|instances):|WearWire\.)""")
        val carried = Regex("""(workDataOf|putExtra)\(.*\b(config|data:)""")
        val bad = mutableListOf<String>()
        for (f in roots.flatMap { r -> r.walkTopDown().filter { it.extension == "kt" }.toList() }) {
            if (f.name in setOf("WidgetStoreKeys.kt", "WidgetCodec.kt")) continue
            f.readLines().forEachIndexed { i, line ->
                val ok = "WidgetCodec." in line || line.trimEnd().endsWith("!= null,")
                if ((raw.containsMatchIn(line) && !ok) || carried.containsMatchIn(line)) bad += "${f.name}:${i + 1}: ${line.trim()}"
            }
        }
        assertEquals(emptyList<String>(), bad)
    }

    private fun canon(v: Any?): Any? = when (v) {
        is JSONObject -> v.keys().asSequence().sorted().associateWith { canon(v.get(it)) }
        is JSONArray -> (0 until v.length()).map { canon(v.get(it)) }
        is Number -> v.toDouble()
        else -> v
    }
}
