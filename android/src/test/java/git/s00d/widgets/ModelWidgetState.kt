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
    /** A tap's element `set` (`WidgetActionCallback`). */
    private data class TapSet(override val scope: String?, val key: String, val value: Any?) : Cmd
    /** `setWidgetState({patch})` (`WidgetBridgePlugin`). */
    private data class PluginSet(override val scope: String?, val key: String, val value: Any?) : Cmd
    /**
     * A [TapSet] that stops between its read and its write while a [PluginSet] of the same key
     * runs on another thread (the M5 interleaving): both operators must land.
     */
    private data class RacingSets(override val scope: String?, val key: String, val tap: Any?, val plugin: Any?) : Cmd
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
        Arb.bind(Arb.element(scopes), Arb.element(keys), Arb.element(values)) { s, k, v -> TapSet(s, k, v) },
        Arb.bind(Arb.element(scopes), Arb.element(keys), Arb.element(values)) { s, k, v -> PluginSet(s, k, v) },
        Arb.bind(Arb.element(scopes), Arb.element(keys), Arb.element(values), Arb.element(values)) { s, k, a, b -> RacingSets(s, k, a, b) },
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
            else -> v!!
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
                // `null` removes the key from the scope's layer (the default shows again), as in
                // Rust `apply_state_patch` and Swift.
                fun set(key: String, value: Any?) {
                    val old = model.merged(ms)?.get(key)
                    val layer = model.layers.getOrPut(ms) { mutableMapOf() }
                    if (value == null) layer.remove(key) else layer[key] = model.op(old, value)
                }
                fun patch(key: String, value: Any?) = JSONObject().put(key, json(value))
                when (cmd) {
                    // Both paths: one locked read-modify-write of the merged state into the scope.
                    is TapSet -> {
                        WidgetStoreKeys.applySetLocked(p, "w", cmd.scope, defaultsJson, patch(cmd.key, cmd.value))
                        set(cmd.key, cmd.value)
                    }
                    is PluginSet -> {
                        WidgetStoreKeys.applySetLocked(p, "w", cmd.scope, defaultsJson, patch(cmd.key, cmd.value))
                        set(cmd.key, cmd.value)
                    }
                    // The tap read first, so it applies first; the plugin's set lands on top.
                    is RacingSets -> {
                        StateRace.run(
                            p,
                            first = { parked -> WidgetStoreKeys.applySetLocked(parked, "w", cmd.scope, defaultsJson, patch(cmd.key, cmd.tap)) },
                            second = { WidgetStoreKeys.applySetLocked(p, "w", cmd.scope, defaultsJson, patch(cmd.key, cmd.plugin)) },
                        )
                        set(cmd.key, cmd.tap)
                        set(cmd.key, cmd.plugin)
                    }
                    is Replace -> {
                        WidgetStoreKeys.writeState(p, "w", cmd.scope, JSONObject().put(cmd.key, json(cmd.value)), replace = true)
                        model.layers[ms] = cmd.value?.let { mutableMapOf(cmd.key to it) } ?: mutableMapOf()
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

/**
 * Controlled interleaving of two store writers, no timing: [run] starts `first` with prefs that
 * park it after it has read and computed, at its first `edit()` (the write), then runs `second`
 * on another thread until it either finishes or blocks on a monitor (the store lock), then lets
 * `first` write. Without the lock `second` finishes inside `first`'s read-modify-write and one
 * update is lost; with it `second` waits and reads `first`'s write.
 */
internal object StateRace {
    private class Parking(
        val d: android.content.SharedPreferences,
        val beforeWrite: () -> Unit,
    ) : android.content.SharedPreferences by d {
        override fun edit(): android.content.SharedPreferences.Editor = d.edit().also { beforeWrite() }
    }

    fun run(
        prefs: android.content.SharedPreferences,
        first: (android.content.SharedPreferences) -> Unit,
        second: () -> Unit,
    ) {
        val parked = java.util.concurrent.CountDownLatch(1)
        val release = java.util.concurrent.CountDownLatch(1)
        var once = false
        val parking = Parking(prefs) {
            if (!once) {
                once = true
                parked.countDown()
                release.await()
            }
        }
        val errors = java.util.concurrent.ConcurrentLinkedQueue<Throwable>()
        fun start(body: () -> Unit) = Thread { runCatching(body).onFailure { errors.add(it) } }.also { it.start() }
        val a = start { first(parking) }
        parked.await()
        val b = start(second)
        // `b` ran to the end (no lock) or waits for the lock `a` holds: either way `a` may go on.
        while (b.state != Thread.State.BLOCKED && b.state != Thread.State.TERMINATED) Thread.yield()
        release.countDown()
        a.join()
        b.join()
        errors.firstOrNull()?.let { throw it }
    }
}
