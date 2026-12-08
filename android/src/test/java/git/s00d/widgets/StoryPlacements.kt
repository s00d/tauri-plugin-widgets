package git.s00d.widgets

import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.Placements
import git.s00d.widgets.wear.WearTap
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Every placement of every mirrored group (ADR 0014 §5.1) and a tap as a string (§5.2). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryPlacements {
    private val maps = mapOf(
        "group.b" to mapOf("config:z" to "{}"),
        "group.a" to mapOf(
            "config:weather" to "{}",
            "instances:weather" to """[{"id":"paris","title":"Paris"},{"id":"nyc"},{"id":""},{"title":"no id"}]""",
            "config:weather#tokyo" to "{}",
            "config:weather#nyc" to "{}",
            "config:alpha#only" to "{}",
            "config:activity.timer" to "{}",
            "data:nothing" to "{}",
            "instances:noconfig" to """[{"id":"x"}]""",
        ),
        "group.empty" to mapOf("pending_actions" to "[]"),
    )

    /** Given three groups (one without configs), widgets with instance lists, `#` configs and a Live Activity, when listed, then each placement appears once: groups sorted, widgets sorted, default first, then the list order, then the other `#` configs; no activity, no widget without a config. */
    @Test
    fun allPlacementsInOrder() {
        val keys = Placements.all(maps).map { it.key() }
        assertEquals(
            listOf("group.a|alpha#only", "group.a|weather", "group.a|weather#paris", "group.a|weather#nyc", "group.a|weather#tokyo", "group.b|z"),
            keys,
        )
    }

    /** Given placements, when titled, then an instance shows its list title, else `widget · instance`; a default shows the widget id. */
    @Test
    fun titles() {
        assertEquals("Paris", Placements.title(Placement("group.a", "weather", "paris"), maps))
        assertEquals("weather · nyc", Placements.title(Placement("group.a", "weather", "nyc"), maps))
        assertEquals("weather", Placements.title(Placement("group.a", "weather", null), maps))
    }

    /** Given any placement, when its key is parsed back, then it is the same placement; malformed keys parse to nothing. */
    @Test
    fun keyRoundTrip() {
        for (p in Placements.all(maps)) assertEquals(p, Placement.parse(p.key()))
        for (bad in listOf("", "group.a", "|w", "group.a|", "group.a|#x")) assertNull(bad, Placement.parse(bad))
    }

    /** Given a tap with action, payload and set, when encoded and decoded, then the placement and the drawn fields come back; foreign ids decode to nothing. */
    @Test
    fun tapRoundTrip() {
        val p = Placement("group.a", "weather", "paris")
        val tap = JSONObject("""{"action":"refresh","payload":{"k":[1,2]},"set":{"on":"${'$'}toggle"}}""")
        val (q, fields) = WearTap.decode(WearTap.encode(p, tap))!!
        assertEquals(p, q)
        assertEquals(canon(tap), canon(fields))
        val bare = WearTap.decode(WearTap.encode(Placement("group.a", "w", null), JSONObject()))!!
        assertEquals(Placement("group.a", "w", null), bare.first)
        assertEquals(0, bare.second.length())
        for (bad in listOf("", "sel:x", "t1:", "t1:{}", "t1:{\"g\":\"nope\",\"w\":\"w\"}", "t1:{\"g\":\"group.a\",\"w\":\"\"}", "t1:{\"g\":\"group.a\",\"w\":\"w\",\"s\":1}")) {
            assertNull(bad, WearTap.decode(bad))
        }
    }
}
