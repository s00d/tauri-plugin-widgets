package git.s00d.widgets

import android.content.Context
import android.content.SharedPreferences
import androidx.test.core.app.ApplicationProvider
import io.kotest.property.Arb
import io.kotest.property.PropTestConfig
import io.kotest.property.arbitrary.bind
import io.kotest.property.arbitrary.choice
import io.kotest.property.arbitrary.element
import io.kotest.property.arbitrary.list
import io.kotest.property.arbitrary.map
import io.kotest.property.checkAll
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Model: the prefs-backed widget state store (widget layer + placement scopes over `config.state`) against a plain map. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class ModelWidgetState {
    private lateinit var c: Context

    @Before
    fun setUp() {
        c = ApplicationProvider.getApplicationContext()
    }

    private fun prefs(g: String) = c.getSharedPreferences(g, Context.MODE_PRIVATE)

    private sealed interface Cmd {
        val scope: String?
    }
    private data class SetPatch(override val scope: String?, val key: String, val value: Any?) : Cmd
    private data class Clear(override val scope: String?) : Cmd
    private data class Replace(override val scope: String?, val key: String, val value: Any?) : Cmd
    private data class Read(override val scope: String?) : Cmd
    /** Invalid input: an unparsable stored entry (older build, hand edit); reads as no layer. */
    private data class Corrupt(override val scope: String?) : Cmd

    private object JNull

    /** `""` is the invalid instance spelling: the store treats it as the widget scope. */
    private val scopes = listOf(null, "1", "2", "")
    private val keys = listOf("a", "b", "c")
    private val values: List<Any?> = listOf(
        "${'$'}toggle", "${'$'}inc", "${'$'}dec", null, true, false, 0, 7, -3, 1.5, "s",
    )

    private val cmdArb: Arb<Cmd> = Arb.choice(
        Arb.bind(Arb.element(scopes), Arb.element(keys), Arb.element(values)) { s, k, v -> SetPatch(s, k, v) },
        Arb.bind(Arb.element(scopes), Arb.element(keys), Arb.element(values.drop(3))) { s, k, v -> Replace(s, k, v) },
        Arb.element(scopes).map { Clear(it) },
        Arb.element(scopes).map { Read(it) },
        Arb.element(scopes).map { Corrupt(it) },
    )

    private class Model(val defaults: Map<String, Any>?) {
        /** Layers by normalized scope: null = widget layer. */
        val layers = mutableMapOf<String?, MutableMap<String, Any>>()

        fun merged(scope: String?): Map<String, Any>? {
            val parts = listOfNotNull(defaults, layers[null], scope?.let { layers[it] })
            if (parts.isEmpty()) return null
            return parts.fold(mutableMapOf()) { acc, m -> acc.apply { putAll(m) } }
        }

        fun op(old: Any?, v: Any?): Any = when (v) {
            "${'$'}toggle" -> if (old is Boolean) !old else true
            "${'$'}inc", "${'$'}dec" -> {
                val d = if (v == "${'$'}inc") 1 else -1
                if (old is Double && old != Math.rint(old)) old + d else ((old as? Number)?.toLong() ?: 0L) + d
            }
            null -> JNull
            else -> v
        }
    }

    /** JSON → comparable Kotlin (numbers by value, JSON null kept as [JNull]). */
    private fun canon(v: Any?): Any? = when (v) {
        null -> null
        JSONObject.NULL, JNull -> JNull
        is JSONObject -> v.keys().asSequence().associateWith { canon(v.opt(it)) }
        is Map<*, *> -> v.entries.associate { (k, x) -> k to canon(x) }
        is Number -> v.toDouble()
        else -> v
    }

    private fun json(v: Any?): Any = if (v == null || v == JNull) JSONObject.NULL else v

    /** Given generated patch / replace / clear / corrupt sequences (empty instance included), when run on the prefs store and a map model, then every scope reads the same after every step. */
    @OptIn(io.kotest.common.ExperimentalKotest::class)
    @Test
    fun stateStoreAgreesWithAMapModel(): Unit = runBlocking {
        val defaultsArb = Arb.element(listOf(null, mapOf("a" to false, "b" to 2), mapOf("c" to 1.5)))
        var run = 0
        checkAll(PropTestConfig(seed = 20261113L, iterations = 150), defaultsArb, Arb.list(cmdArb, 1..25)) { defaults, cmds ->
            val p: SharedPreferences = prefs("g.model.${run++}")
            val model = Model(defaults)
            val defaultsJson = defaults?.let { JSONObject(it) }
            for ((i, cmd) in cmds.withIndex()) {
                val sc = WidgetStoreKeys.scopedId("w", cmd.scope)
                val ms = cmd.scope?.ifEmpty { null }
                when (cmd) {
                    // `setWidgetState(patch)` / a tap's `set`: applied to the merged state, stored in the scope.
                    is SetPatch -> {
                        val cur = WidgetStoreKeys.readState(p, "w", cmd.scope, defaultsJson)
                        val patch = JSONObject().put(cmd.key, json(cmd.value))
                        WidgetStoreKeys.writeState(p, "w", cmd.scope, WidgetStoreKeys.applySet(cur, patch))
                        val old = model.merged(ms)?.get(cmd.key)
                        model.layers.getOrPut(ms) { mutableMapOf() }[cmd.key] = model.op(old, cmd.value)
                    }
                    is Replace -> {
                        WidgetStoreKeys.writeState(p, "w", cmd.scope, JSONObject().put(cmd.key, json(cmd.value)), replace = true)
                        model.layers[ms] = mutableMapOf(cmd.key to (cmd.value ?: JNull))
                    }
                    is Clear -> {
                        WidgetStoreKeys.clearState(p, "w", cmd.scope)
                        model.layers.remove(ms)
                    }
                    is Corrupt -> {
                        p.edit().putString(WidgetSanitizer.sanitizeKey(WidgetStoreKeys.STATE_PREFIX + sc), "{bad").commit()
                        model.layers.remove(ms)
                    }
                    is Read -> Unit
                }
                for (s in scopes) {
                    assertEquals("step $i $cmd scope $s ($sc) in $cmds", canon(model.merged(s?.ifEmpty { null })), canon(WidgetStoreKeys.readState(p, "w", s, defaultsJson)))
                }
            }
            assertTrue(cmds.isNotEmpty())
        }
        Unit
    }
}
