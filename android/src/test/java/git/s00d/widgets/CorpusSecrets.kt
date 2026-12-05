package git.s00d.widgets

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import java.io.File
import java.net.InetAddress
import java.net.ServerSocket
import javax.crypto.KeyGenerator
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

/** ADR 0008 §4–5 on Android: the shared fill corpus, the encrypted store, no redirects with
 *  a secret header, the refresh tap's throttle. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class CorpusSecrets {
    private val ctx: Context = ApplicationProvider.getApplicationContext()
    private val keystore = Secrets.key

    @Before
    fun softwareKey() {
        // Robolectric has no AndroidKeyStore: the same AES-256-GCM path with a software key.
        val k = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()
        Secrets.key = { k }
    }

    @After
    fun restoreKey() {
        Secrets.key = keystore
    }

    /** Given `tests/fixtures/validate/secret-*.json` (also read by Rust, the CLI and Swift),
     *  when each is filled, then the request (or nothing / secret-missing) is the fixture's. */
    @Test
    fun sharedFixturesFill() {
        val dir = File(System.getProperty("fixtures.root") ?: "../tests/fixtures", "validate")
        val files = dir.listFiles { f -> f.name.startsWith("secret-") }!!.sortedBy { it.name }
        assertTrue(files.size >= 14)
        for (f in files) {
            val fx = JSONObject(f.readText())
            val c = fx.optJSONObject("ctx") ?: JSONObject()
            val ctx = Resolve.Context(0, c.optString("locale", ""), c.opt("instance") as? String, env = c.opt("env"))
            val secrets = fx.getJSONObject("secrets")
            val listed = fx.optJSONArray("secretHosts")
            val hosts = (0 until (listed?.length() ?: 0)).map { listed!!.getString(it) }
            val got: Any? = when (val r = Secrets.request(fx.getJSONObject("config"), ctx, hosts) { secrets.opt(it) as? String }) {
                is Secrets.Filled.Request -> JSONObject().put("url", r.request.url).put("headers", JSONObject(r.request.headers))
                Secrets.Filled.NoRequest -> null
                Secrets.Filled.SecretMissing -> "secret-missing"
                Secrets.Filled.SecretHostNotAllowed -> "secret-host-not-allowed"
            }
            assertEquals(f.name, canon(fx.opt("fetch")), canon(got))
        }
    }

    /** Given the app's `secretHosts` stored at the plugin's load, when read back, then it is
     *  the list, kept apart from the secret slots, and empty after an app update until the
     *  plugin loads again; an empty list removes it. Host rules as
     *  Rust `secrets::source_host` / `host_listed`: exact names and `*.domain` subdomains
     *  without case or port; user info, a backslash or a look-alike never match. */
    @Test
    fun secretHostsStoreAndRules() {
        Secrets.setHosts(ctx, listOf("api.example.com", "*.example.org"))
        assertEquals(listOf("api.example.com", "*.example.org"), Secrets.hosts(ctx))
        assertNull(Secrets.get(ctx, "", Secrets.HOSTS_KEY))
        // An app update (new lastUpdateTime) may ship another list: none until the app runs.
        val info = org.robolectric.Shadows.shadowOf(ctx.packageManager).getInternalMutablePackageInfo(ctx.packageName)
        info.lastUpdateTime += 1
        assertEquals(emptyList<String>(), Secrets.hosts(ctx))
        Secrets.setHosts(ctx, listOf("api.example.com"))
        assertEquals(listOf("api.example.com"), Secrets.hosts(ctx))
        Secrets.setHosts(ctx, emptyList())
        assertEquals(emptyList<String>(), Secrets.hosts(ctx))
        assertFalse(ctx.getSharedPreferences(Secrets.PREFS, Context.MODE_PRIVATE).contains(Secrets.HOSTS_KEY))

        assertEquals("api.example.com", Secrets.sourceHost("https://API.example.com:8443/x?y#z"))
        assertNull(Secrets.sourceHost("https://api.example.com@evil.example/"))
        assertNull(Secrets.sourceHost("https://api.example.com\\@evil.example/"))
        assertNull(Secrets.sourceHost("https://[::1]/"))
        assertNull(Secrets.sourceHost("no-scheme"))
        val list = listOf("api.example.com", "*.example.org")
        assertTrue(Secrets.hostListed("api.example.com", list))
        assertTrue(Secrets.hostListed("a.b.example.org", list))
        assertFalse(Secrets.hostListed("example.org", list))
        assertFalse(Secrets.hostListed("evilexample.org", list))
        assertFalse(Secrets.hostListed("api.example.com.evil", list))
        assertFalse(Secrets.hostListed("api.example.com", emptyList()))
    }

    /** Given a stored secret, when read back, then it round-trips; the prefs hold only
     *  ciphertext; a value copied to another slot does not decrypt (AAD); delete removes it. */
    @Test
    fun encryptedStoreChain() {
        val marker = "test-value-P4SECRET"
        Secrets.put(ctx, "group.a", "api_token", marker)
        assertEquals(marker, Secrets.get(ctx, "group.a", "api_token"))
        val prefs = ctx.getSharedPreferences(Secrets.PREFS, Context.MODE_PRIVATE)
        assertFalse(prefs.all.toString().contains(marker))
        prefs.edit().putString("group.b/api_token", prefs.getString("group.a/api_token", null)).commit()
        assertNull(Secrets.get(ctx, "group.b", "api_token"))
        assertTrue(Secrets.delete(ctx, "group.a", "api_token"))
        assertFalse(Secrets.delete(ctx, "group.a", "api_token"))
        assertNull(Secrets.get(ctx, "group.a", "api_token"))
    }

    /** Given a server that redirects, when a request carries a secret, then the redirect is
     *  not followed (a failed fetch) and the other host never sees the header. */
    @Test
    fun noRedirectWithASecretHeader() {
        // Loopback server: answers every request with a redirect to /steal; records each.
        val seen = java.util.Collections.synchronizedList(mutableListOf<String>())
        val server = ServerSocket(0, 8, InetAddress.getByName("127.0.0.1"))
        val serving = Thread {
            while (!server.isClosed) {
                val s = runCatching { server.accept() }.getOrNull() ?: break
                s.use {
                    val lines = it.getInputStream().bufferedReader().let { r ->
                        generateSequence { r.readLine() }.takeWhile { l -> l.isNotEmpty() }.toList()
                    }
                    val auth = lines.firstOrNull { l -> l.startsWith("Authorization:", ignoreCase = true) }
                    seen += "${lines.first().split(' ')[1]} ${auth?.substringAfter(':')?.trim()}"
                    it.getOutputStream().write(
                        "HTTP/1.1 302 Found\r\nLocation: /steal\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".toByteArray(),
                    )
                }
            }
        }.apply { start() }
        try {
            val base = "http://127.0.0.1:${server.localPort}"
            val config = JSONObject("""{"source":{"url":"$base/w","headers":{"Authorization":"Bearer {{secret.t}}"}}}""")
            val r = Secrets.request(config, Resolve.Context(0, "en"), listOf("127.0.0.1")) { "test-value-1" } as Secrets.Filled.Request
            assertTrue(r.withSecret)
            assertNull(WidgetSource.get(r.request, followRedirects = !r.withSecret))
            assertEquals(listOf("/w Bearer test-value-1"), seen.toList())
        } finally {
            server.close()
            serving.join()
        }
    }

    /** Given cached responses of three placements — one whose own config names `api_token`
     *  in a header, one inheriting a widget config that names it, one naming another secret —
     *  when `api_token` is stored or deleted, then exactly the first two become due (the
     *  response kept, no throttle) and get a queued source fetch each. */
    @Test
    fun secretChangeRefetchesThePlacementsNamingIt() {
        androidx.work.testing.WorkManagerTestInitHelper.initializeTestWorkManager(ctx)
        val names = """{"source":{"url":"https://a.example/w","headers":{"Authorization":"Bearer {{secret.api_token }}"}}}"""
        val other = """{"source":{"url":"https://a.example/w","headers":{"X":"{{secret.other}}"}}}"""
        ctx.getSharedPreferences("group.s", Context.MODE_PRIVATE).edit()
            .putString("config:w#a", names).putString("config:v", names).putString("config:u", other).commit()
        val now = System.currentTimeMillis()
        for (id in listOf("w#a", "v#b", "u")) WidgetSource.write(ctx, id, """{"x":1}""", now)

        assertEquals(listOf("v#b", "w#a"), WidgetSource.secretChanged(ctx, "group.s", "api_token"))
        assertNull(WidgetSource.read(ctx, "w#a").attempt)
        assertNull(WidgetSource.read(ctx, "v#b").attempt)
        assertEquals(1, (WidgetSource.read(ctx, "v#b").data as JSONObject).getInt("x"))
        assertEquals(now, WidgetSource.read(ctx, "u").attempt)
        val wm = androidx.work.WorkManager.getInstance(ctx)
        for (id in listOf("w#a", "v#b")) {
            assertEquals(id, 1, wm.getWorkInfosForUniqueWork(WidgetSource.workName("group.s", id)).get().size)
        }
        assertTrue(wm.getWorkInfosForUniqueWork(WidgetSource.workName("group.s", "u")).get().isEmpty())
    }

    /** Given a fetched response, when refresh taps come, then the first after a minute makes
     *  it due (response kept) and one within a minute of the last attempt does nothing. */
    @Test
    fun refreshThrottle() {
        WidgetSource.write(ctx, "w#a", """{"temp":1}""", 1_000)
        assertFalse(WidgetSource.markStale(ctx, "w#a", 30_000))
        assertTrue(WidgetSource.markStale(ctx, "w#a", 61_000))
        val cached = WidgetSource.read(ctx, "w#a")
        assertNull(cached.attempt)
        assertEquals(1, (cached.data as JSONObject).getInt("temp"))
        WidgetSource.stampAttempt(ctx, "w#a", 100_000)
        assertFalse(WidgetSource.markStale(ctx, "w#a", 120_000))
        WidgetSource.recordError(ctx, "w#a", "secret-missing")
        assertEquals("secret-missing", WidgetSource.error(ctx, "w#a"))
        WidgetSource.write(ctx, "w#a", "{}", 200_000)
        assertNull(WidgetSource.error(ctx, "w#a"))
    }

    /** Given placements with and without a `source`, when the app calls `refreshWidgetSource`,
     *  then each goes the tap's path: a fetch is queued (`started`), one within a minute of
     *  the last attempt is `throttled`, a widget without a source is `no-source`, a secret for
     *  an unlisted host is refused; over several placements any started fetch wins. */
    @Test
    fun appRefreshTakesTheTapPath() {
        androidx.work.testing.WorkManagerTestInitHelper.initializeTestWorkManager(ctx)
        val src = """{"source":{"url":"https://a.example/w"}}"""
        val secret = """{"source":{"url":"https://evil.example/w","headers":{"A":"{{secret.k}}"}}}"""
        ctx.getSharedPreferences("group.r", Context.MODE_PRIVATE).edit()
            .putString("config:w", src).putString("config:plain", """{"small":{"type":"text"}}""")
            .putString("config:s", secret).commit()
        val wm = androidx.work.WorkManager.getInstance(ctx)
        val t = 10_000_000L

        assertEquals("started", WidgetSource.refreshNow(ctx, "group.r", "w", listOf("a"), t))
        assertEquals(1, wm.getWorkInfosForUniqueWork(WidgetSource.workName("group.r", "w#a")).get().size)
        WidgetSource.stampAttempt(ctx, "w#a", t) // the worker started the fetch
        assertEquals("throttled", WidgetSource.refreshNow(ctx, "group.r", "w", listOf("a"), t + 30_000))
        assertEquals("started", WidgetSource.refreshNow(ctx, "group.r", "w", listOf("a", "b"), t + 30_000))
        assertEquals("started", WidgetSource.refreshNow(ctx, "group.r", "w", listOf("a"), t + 61_000))

        assertEquals("no-source", WidgetSource.refreshNow(ctx, "group.r", "plain", emptyList(), t))
        assertEquals("no-source", WidgetSource.refreshNow(ctx, "group.r", "missing", listOf(null), t))
        assertEquals("secret-host-not-allowed", WidgetSource.refreshNow(ctx, "group.r", "s", emptyList(), t))
        assertTrue(wm.getWorkInfosForUniqueWork(WidgetSource.workName("group.r", "s")).get().isEmpty())
    }
}
