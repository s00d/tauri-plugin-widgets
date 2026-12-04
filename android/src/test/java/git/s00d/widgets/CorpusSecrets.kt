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
        assertTrue(files.size >= 7)
        for (f in files) {
            val fx = JSONObject(f.readText())
            val c = fx.optJSONObject("ctx") ?: JSONObject()
            val ctx = Resolve.Context(0, c.optString("locale", ""), c.opt("instance") as? String, env = c.opt("env"))
            val secrets = fx.getJSONObject("secrets")
            val got: Any? = when (val r = Secrets.request(fx.getJSONObject("config"), ctx) { secrets.opt(it) as? String }) {
                is Secrets.Filled.Request -> JSONObject().put("url", r.request.url).put("headers", JSONObject(r.request.headers))
                Secrets.Filled.NoRequest -> null
                Secrets.Filled.SecretMissing -> "secret-missing"
            }
            assertEquals(f.name, canon(fx.opt("fetch")), canon(got))
        }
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
            val r = Secrets.request(config, Resolve.Context(0, "en")) { "test-value-1" } as Secrets.Filled.Request
            assertTrue(r.withSecret)
            assertNull(WidgetSource.get(r.request, followRedirects = !r.withSecret))
            assertEquals(listOf("/w Bearer test-value-1"), seen.toList())
        } finally {
            server.close()
            serving.join()
        }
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
}
