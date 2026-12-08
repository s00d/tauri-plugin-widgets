package git.s00d.widgets

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import android.os.Looper

/** The store owner's new entry points (ADR 0014 step 1): one locked map update, the meta stamp,
 *  state reads over any lookup, and the group registry every writer goes through. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryStoreUpdate {
    private val ctx: Context get() = RuntimeEnvironment.getApplication()

    /** Given a group with keys, when updateLocked changes one key, removes one and leaves the rest, then only those keys change, the nonce goes up by one with the stamp, and a no-change update writes nothing. */
    @Test
    fun updateLockedWritesTheDiffAndBumpsTheNonce() {
        val prefs = WidgetStoreKeys.prefs(ctx, "group.store.a")
        prefs.edit().putString("config:w", "{}").putString("data:w", "{\"a\":1}").putString("keep", "x")
            .putString(WidgetStoreKeys.META_NONCE, "4").putLong("number", 7L).commit()
        val seen = mutableListOf<String?>()
        val l = SharedPreferences.OnSharedPreferenceChangeListener { _, k -> seen += k }
        prefs.registerOnSharedPreferenceChangeListener(l)

        assertTrue(WidgetStoreKeys.updateLocked(prefs) { m -> m["data:w"] = "{\"a\":2}"; m.remove("config:w"); true })
        assertEquals("{\"a\":2}", WidgetStoreKeys.read(prefs, "data:w"))
        assertNull(WidgetStoreKeys.read(prefs, "config:w"))
        assertEquals("x", prefs.getString("keep", null))
        assertEquals(7L, prefs.getLong("number", 0L))
        assertEquals("5", WidgetStoreKeys.read(prefs, WidgetStoreKeys.META_NONCE))
        assertTrue(WidgetStoreKeys.read(prefs, WidgetStoreKeys.META_UPDATED_AT)!!.toLong() > 0)
        shadowOf(Looper.getMainLooper()).idle()
        assertFalse("unchanged keys are not rewritten", "keep" in seen)

        seen.clear()
        assertFalse(WidgetStoreKeys.updateLocked(prefs) { m -> m["data:w"] = "ignored"; false })
        assertEquals("{\"a\":2}", WidgetStoreKeys.read(prefs, "data:w"))
        assertEquals("5", WidgetStoreKeys.read(prefs, WidgetStoreKeys.META_NONCE))
        shadowOf(Looper.getMainLooper()).idle()
        assertTrue(seen.isEmpty())
        prefs.unregisterOnSharedPreferenceChangeListener(l)
    }

    /** Given a missing nonce, when bumpMeta runs twice at fixed times, then the nonce counts from 1 and the stamp is the given time. */
    @Test
    fun bumpMetaCountsFromOne() {
        val m = mutableMapOf<String, String>()
        WidgetStoreKeys.bumpMeta(m, 10L)
        WidgetStoreKeys.bumpMeta(m, 20L)
        assertEquals("2", m.text(WidgetStoreKeys.META_NONCE))
        assertEquals("20", m.text(WidgetStoreKeys.META_UPDATED_AT))
    }

    /** Given defaults, widget state and placement state, when read from prefs and from a plain map lookup, then both merge the same; nextState removes null keys. */
    @Test
    fun readStateOverAnyLookupAndNextState() {
        val prefs = WidgetStoreKeys.prefs(ctx, "group.store.b")
        prefs.edit().putString("state:w", "{\"a\":1,\"b\":1}").putString("state:w#7", "{\"b\":2}").commit()
        val map = prefs.all.mapValues { it.value as String }
        val defaults = JSONObject("{\"a\":0,\"c\":3}")
        val fromPrefs = WidgetStoreKeys.readState(prefs, "w", "7", defaults).toString()
        val fromMap = WidgetStoreKeys.readState({ k: String -> map[k] }, "w", "7", defaults).toString()
        assertEquals(fromPrefs, fromMap)
        JSONObject(fromMap).let { o -> assertEquals(listOf(1, 2, 3), listOf(o.getInt("a"), o.getInt("b"), o.getInt("c"))) }
        val next = WidgetStoreKeys.nextState("{\"a\":1,\"b\":2}", JSONObject("{\"b\":null,\"c\":true}"))
        assertFalse(next.has("b"))
        assertEquals(1, next.getInt("a"))
        assertTrue(next.getBoolean("c"))
    }

    /** Given an empty registry, when two groups are opened for writing (one twice) and an action is queued in a third, then the registry lists the three sorted, and the change listener fires once per new group until unregistered. */
    @Test
    fun registryRecordsEveryWrittenGroupOnce() {
        var fired = 0
        val off = WidgetStoreKeys.onGroupsChanged(ctx) { fired++ }
        WidgetStoreKeys.prefs(ctx, "group.reg.b")
        WidgetStoreKeys.prefs(ctx, "group.reg.a")
        WidgetStoreKeys.prefs(ctx, "group.reg.a")
        WidgetStoreKeys.enqueueAction(ctx, "group.reg.c", "tap", null, "w")
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(listOf("group.reg.a", "group.reg.b", "group.reg.c"), WidgetStoreKeys.groups(ctx))
        assertEquals(3, fired)
        off()
        WidgetStoreKeys.prefs(ctx, "group.reg.d")
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(3, fired)
        assertEquals(4, WidgetStoreKeys.groups(ctx).size)
    }
}
