package git.s00d.widgets

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import git.s00d.widgets.wear.Blobs
import git.s00d.widgets.wear.ExtrasWire
import git.s00d.widgets.wear.Extras
import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.WatchSource
import git.s00d.widgets.wear.WearWire
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import javax.crypto.KeyGenerator

/**
 * The watch's own `source` fetch (ADR 0014 §6.1): the freshest of its cache and the phone's
 * mirrored response, the due rule, the request with the watch's secrets, failures. Time is a
 * number; the network is a [FakeHttp].
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryWearSource {
    private val ctx: Context = ApplicationProvider.getApplicationContext()
    private val g = "group.e2e.src"
    private val keystore = Secrets.key
    private val now = 1_765_100_000_000L
    private val blobs = HashMap<String, ByteArray>()

    /** Scripted responses by url, the requests seen (url, headers, followRedirects). */
    private class FakeHttp(val responses: MutableMap<String, String?> = mutableMapOf()) : Http {
        val seen = mutableListOf<Triple<String, Map<String, String>, Boolean>>()
        override fun get(req: Resolve.SourceRequest, followRedirects: Boolean): String? {
            seen += Triple(req.url, req.headers, followRedirects)
            return responses[req.url]
        }
    }

    @Before
    fun setUp() {
        val k = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()
        Secrets.key = { k }
        ctx.getSharedPreferences(WidgetStoreKeys.FETCHED_PREFS, Context.MODE_PRIVATE).edit().clear().commit()
        ctx.getSharedPreferences(Secrets.PREFS, Context.MODE_PRIVATE).edit().clear().commit()
    }

    @After
    fun tearDown() {
        Secrets.key = keystore
    }

    private fun config(url: String, headers: String = "{}", minutes: Int = 15) =
        """{"version":1,"source":{"url":"$url","headers":$headers,"refreshMinutes":$minutes},"small":{"type":"text","content":"{{data.v}}"}}"""

    /** A watch replica map with the phone's response mirrored as a `fetched:` blob at [ts]. */
    private fun map(config: String, phone: String? = null, ts: Long? = null, extra: Map<String, String> = emptyMap()): Map<String, String> {
        val m = HashMap<String, String>()
        m["config:w"] = config
        m.putAll(extra)
        if (phone != null && ts != null) {
            val bytes = phone.toByteArray()
            val sha = Blobs.sha256(bytes)
            blobs[sha] = bytes
            m[WearWire.MIRROR_EXTRAS] = ExtrasWire.text(Extras(mapOf(Blobs.FETCHED + "w" to sha), mapOf("w" to ts), null))!!
        }
        return m
    }

    private val p = Placement(g, "w", null)

    /** Given a phone response newer than the watch's, then the phone's is drawn; given the watch's newer, then the watch's (both ways). */
    @Test
    fun freshestWins() {
        val m = map(config("https://api.example.com/v"), """{"v":"phone"}""", now - 1000)
        SourceFetch.write(ctx, WatchSource.cacheKey(p), """{"v":"watch"}""", now - 5000)
        assertEquals("phone", (WatchSource.data(ctx, p, m, blobs::get).first as JSONObject).getString("v"))
        SourceFetch.write(ctx, WatchSource.cacheKey(p), """{"v":"watch"}""", now)
        val (data, ts) = WatchSource.data(ctx, p, m, blobs::get)
        assertEquals("watch", (data as JSONObject).getString("v"))
        assertEquals(now, ts)
        assertEquals("a mirrored ts whose blob is not here yet does not win", "watch",
            (WatchSource.data(ctx, p, map(config("https://x/"), """{"v":"late"}""", now + 10).also { blobs.clear() }, blobs::get).first as JSONObject).getString("v"))
    }

    /** Given a placement's source, then it is due with nothing cached, not due within its minutes after either side fetched, due after them, and due again after a newer `source-due:` stamp. */
    @Test
    fun dueRule() {
        val c = config("https://api.example.com/v", minutes = 15)
        assertTrue(WatchSource.due(ctx, p, map(c), now))
        assertFalse("the phone's response counts", WatchSource.due(ctx, p, map(c, """{"v":1}""", now - 60_000), now))
        assertTrue(WatchSource.due(ctx, p, map(c, """{"v":1}""", now - 16 * 60_000), now))
        SourceFetch.write(ctx, WatchSource.cacheKey(p), """{"v":2}""", now - 60_000)
        assertFalse(WatchSource.due(ctx, p, map(c), now))
        assertTrue("source-due forces one", WatchSource.due(ctx, p, map(c, extra = mapOf("source-due:w" to (now - 1000).toString())), now))
        assertFalse("no source, never due", WatchSource.due(ctx, p, map("""{"version":1,"small":{"type":"text","content":"x"}}"""), now))
        assertEquals(listOf(p), WatchSource.duePlacements(ctx, mapOf(g to map(c, extra = mapOf("source-due:w" to now.toString()))), now))
    }

    /**
     * Given a placement whose last fetch found its secret missing (backing off by its minutes;
     * found by wear-e2e S12), when the watch stores a new value of that secret, then the
     * placement is due at once; a placement naming another secret is left alone.
     */
    @Test
    fun secretChangeMakesNamingPlacementsDue() {
        Secrets.setMirroredHosts(ctx, listOf("api.example.com"))
        val m = map(config("https://api.example.com/v", """{"Authorization":"Bearer {{secret.TOKEN}}"}"""),
            extra = mapOf("config:o" to config("https://api.example.com/o", """{"X":"{{secret.OTHER}}"}""")))
        val o = Placement(g, "o", null)
        assertEquals("secret-missing", WatchSource.fetch(ctx, p, m, FakeHttp(), now, final = true))
        SourceFetch.write(ctx, WatchSource.cacheKey(o), """{"v":1}""", now)
        assertFalse(WatchSource.due(ctx, p, m, now + 1000))
        assertEquals(listOf(p), WatchSource.secretsChanged(ctx, g, m, setOf("TOKEN"), now + 1000))
        assertTrue(WatchSource.due(ctx, p, m, now + 1000))
        assertFalse(WatchSource.due(ctx, o, m, now + 1000))
    }

    /** Given hosts the phone mirrored, when the watch app is updated (a new install stamp), then they still count: they are not stamped like the app's own `secretHosts`. */
    @Test
    fun mirroredHostsSurviveAnAppUpdate() {
        val pkg = org.robolectric.Shadows.shadowOf(ctx.packageManager).getInternalMutablePackageInfo(ctx.packageName)
        pkg.lastUpdateTime = 1_000L
        Secrets.setMirroredHosts(ctx, listOf("api.example.com"))
        Secrets.put(ctx, g, "TOKEN", "s3cret")
        pkg.lastUpdateTime = 2_000L
        assertEquals(listOf("api.example.com"), Secrets.mirroredHosts(ctx))
        val http = FakeHttp(mutableMapOf("https://api.example.com/v" to """{"v":"ok"}"""))
        assertEquals("ok", WatchSource.fetch(ctx, p, map(config("https://api.example.com/v", """{"Authorization":"Bearer {{secret.TOKEN}}"}""")), http, now, final = true))
    }

    /** Given a secret header for a listed host, then the request carries it and follows no redirect; given an unlisted host, then nothing is sent and the cache records `secret-host-not-allowed`; given no secret, `secret-missing`. */
    @Test
    fun secretsGoOnlyToListedHosts() {
        Secrets.setMirroredHosts(ctx, listOf("api.example.com"))
        Secrets.put(ctx, g, "TOKEN", "s3cret")
        val http = FakeHttp(mutableMapOf("https://api.example.com/v" to """{"v":"ok"}"""))
        val m = map(config("https://api.example.com/v", """{"Authorization":"Bearer {{secret.TOKEN}}"}"""))
        assertEquals("ok", WatchSource.fetch(ctx, p, m, http, now, final = true))
        assertEquals(Triple("https://api.example.com/v", mapOf("Authorization" to "Bearer s3cret"), false), http.seen.single())
        assertEquals("ok", (WatchSource.data(ctx, p, m, blobs::get).first as JSONObject).getString("v"))

        val other = map(config("https://evil.example.org/v", """{"Authorization":"Bearer {{secret.TOKEN}}"}"""))
        assertEquals("secret-host-not-allowed", WatchSource.fetch(ctx, Placement(g, "w", "b"), other, http, now, final = true))
        assertEquals(1, http.seen.size)
        assertEquals("secret-host-not-allowed", SourceFetch.error(ctx, WatchSource.cacheKey(Placement(g, "w", "b"))))

        Secrets.delete(ctx, g, "TOKEN")
        assertEquals("secret-missing", WatchSource.fetch(ctx, Placement(g, "w", "c"), m, http, now, final = true))
        assertEquals(1, http.seen.size)
    }

    /** Given a failing request, then the cached response is kept; a retry records nothing, the final attempt records `fetch-failed` and backs off by the refresh interval. */
    @Test
    fun failureKeepsCache() {
        val http = FakeHttp()
        val m = map(config("https://api.example.com/v"))
        SourceFetch.write(ctx, WatchSource.cacheKey(p), """{"v":"old"}""", now - 20 * 60_000)
        assertEquals("fetch-failed", WatchSource.fetch(ctx, p, m, http, now, final = false))
        assertNull(SourceFetch.error(ctx, WatchSource.cacheKey(p)))
        assertEquals("fetch-failed", WatchSource.fetch(ctx, p, m, http, now, final = true))
        assertEquals("fetch-failed", SourceFetch.error(ctx, WatchSource.cacheKey(p)))
        assertEquals("old", (WatchSource.data(ctx, p, m, blobs::get).first as JSONObject).getString("v"))
        assertFalse(WatchSource.due(ctx, p, m, now + 60_000))
    }

    /** Given `{{instance}}` and `{{env.platform}}` in the url, then each placement requests its own url on `wearos`, cached under its own group-scoped key. */
    @Test
    fun perPlacementRequest() {
        val http = FakeHttp(mutableMapOf("https://api.example.com/a/wearos" to """{"v":"a"}""", "https://api.example.com/b/wearos" to """{"v":"b"}"""))
        val m = map(config("https://api.example.com/{{instance}}/{{env.platform}}"))
        assertEquals("ok", WatchSource.fetch(ctx, Placement(g, "w", "a"), m, http, now, final = true))
        assertEquals("ok", WatchSource.fetch(ctx, Placement(g, "w", "b"), m, http, now, final = true))
        assertEquals(listOf("https://api.example.com/a/wearos", "https://api.example.com/b/wearos"), http.seen.map { it.first })
        assertEquals("b", (WatchSource.data(ctx, Placement(g, "w", "b"), m, blobs::get).first as JSONObject).getString("v"))
        assertEquals("another group's placement of the same id has its own cache", null,
            WatchSource.data(ctx, Placement("group.e2e.other", "w", "b"), m, blobs::get).first)
    }
}
