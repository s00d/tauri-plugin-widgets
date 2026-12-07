package git.s00d.widgets

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import git.s00d.widgets.wear.Blobs
import git.s00d.widgets.wear.WearWire
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.ByteArrayOutputStream
import kotlin.random.Random

/** Content-addressed blobs (ADR 0014 §7): images and fetched responses travel once, by sha. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class StoryWearBlobs {
    private val a = "group.e2e.a"
    private val config = """{"version":1,"small":{"type":"vstack","children":[{"type":"image","asset":"logo"},{"type":"image","url":"https://img.example.com/y.png"}]},"source":{"url":"https://api.example.com/w"}}"""

    private fun png(w: Int, h: Int, seed: Int = 1, noise: Boolean = false, alpha: Boolean = true, jpeg: Boolean = false): ByteArray {
        val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        val r = Random(seed)
        for (y in 0 until h) for (x in 0 until w) {
            val c = if (noise) r.nextInt() else (seed * 0x10101 + x * 3 + y)
            bmp.setPixel(x, y, if (alpha) c or (0x80 shl 24) else c or (0xFF shl 24))
        }
        val format = if (jpeg) Bitmap.CompressFormat.JPEG else Bitmap.CompressFormat.PNG
        return ByteArrayOutputStream().also { bmp.compress(format, 100, it) }.toByteArray()
    }

    private fun rig(vararg watches: String = arrayOf("w1")): WearRig {
        val rig = WearRig(*watches)
        rig.sourceBytes["image:asset:logo|$a"] = png(32, 32, 1)
        rig.sourceBytes["image:url:https://img.example.com/y.png|$a"] = png(16, 16, 2)
        rig.sourceBytes["fetched:w|$a"] = """{"temp":21}""".toByteArray()
        rig.sources[a] = mutableMapOf("w" to SourceFetch.Cached(org.json.JSONObject("""{"temp":21}"""), 1000L, null))
        return rig
    }

    private fun stored(rig: WearRig, w: String) = rig.logs.count { it.startsWith("$w: blob stored") }

    /** Given an image-store image, a url image and a fetched response, when mirrored, then each becomes one blob item and the watch stores each once, bytes matching their sha. */
    @Test
    fun imagesAndResponsesTravelOnce() {
        val rig = rig()
        rig.write(a, "config:w" to config)
        rig.settle()
        val extras = WearWire.storedExtras(rig.store("w1", a))
        assertEquals(setOf("image:asset:logo", "image:url:https://img.example.com/y.png", "fetched:w"), extras.blobs.keys)
        assertEquals(1000L, extras.fetchedTs["w"])
        assertEquals(3, stored(rig, "w1"))
        assertEquals(3, rig.net.items("phone").count { it.path.startsWith(WearWire.PATH_BLOB) })
        val dir = rig.blobDir("w1")
        for (sha in extras.blobs.values) assertEquals(sha, Blobs.sha256(java.io.File(dir, sha).readBytes()))
        assertEquals("""{"temp":21}""", String(java.io.File(dir, extras.blobs.getValue("fetched:w")).readBytes()))
        rig.phone.mirror(); rig.watch().start()
        rig.settle()
        assertEquals("nothing fetched twice", 3, stored(rig, "w1"))
        assertEquals(0, rig.watch().status().getInt("blobsMissing"))
    }

    /** Given a mirrored image, when it changes, then it gets a new sha, the old blob item is deleted after the new context is put, and the watch keeps the old file as cache (within the budget). */
    @Test
    fun changedImageGetsNewSha() {
        val rig = rig()
        rig.write(a, "config:w" to config)
        rig.settle()
        val old = WearWire.storedExtras(rig.store("w1", a)).blobs.getValue("image:asset:logo")
        rig.sourceBytes["image:asset:logo|$a"] = png(32, 32, 9)
        rig.phone.mirror()
        rig.settle()
        val new = WearWire.storedExtras(rig.store("w1", a)).blobs.getValue("image:asset:logo")
        assertTrue(old != new)
        assertFalse(rig.net.items("phone").any { it.path == WearWire.PATH_BLOB + old })
        assertTrue("the old blob stays as cache within the budget", java.io.File(rig.blobDir("w1"), old).exists())
        assertTrue(java.io.File(rig.blobDir("w1"), new).exists())
        assertTrue(rig.surfaces.getValue("w1").redraws.any { a in it })
    }

    /** Given a photo far over 64 KiB, when it becomes a blob, then the watch bytes are at most 64 KiB and 256 px on the long side; an opaque photo (a JPEG) stays a JPEG. */
    @Test
    fun largeImagesAreReEncoded() {
        val rig = rig()
        rig.sourceBytes["image:asset:logo|$a"] = png(1024, 600, 3, noise = true)
        rig.sourceBytes["image:url:https://img.example.com/y.png|$a"] = png(800, 800, 4, noise = true, alpha = false, jpeg = true)
        assertTrue(rig.sourceBytes.getValue("image:asset:logo|$a").size > WireLimits.WATCH_IMAGE_MAX_BYTES)
        rig.write(a, "config:w" to config)
        rig.settle()
        val blobs = WearWire.storedExtras(rig.store("w1", a)).blobs
        for (ref in listOf("image:asset:logo", "image:url:https://img.example.com/y.png")) {
            val bytes = java.io.File(rig.blobDir("w1"), blobs.getValue(ref)).readBytes()
            assertTrue("$ref ${bytes.size}", bytes.size <= WireLimits.WATCH_IMAGE_MAX_BYTES)
            val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, o)
            assertTrue(maxOf(o.outWidth, o.outHeight) <= WireLimits.WATCH_IMAGE_MAX_PX)
        }
        val jpeg = java.io.File(rig.blobDir("w1"), blobs.getValue("image:url:https://img.example.com/y.png")).readBytes()
        assertEquals(0xFF.toByte(), jpeg[0]); assertEquals(0xD8.toByte(), jpeg[1])
    }

    /** Given a blob item whose bytes do not hash to its sha, when the watch fetches it, then it is refused and stays missing. */
    @Test
    fun wrongShaRefused() {
        val rig = rig()
        rig.write(a, "config:w" to config)
        rig.settle()
        val sha = WearWire.storedExtras(rig.store("w1", a)).blobs.getValue("image:asset:logo")
        java.io.File(rig.blobDir("w1"), sha).delete()
        rig.net.link("phone").put(WearWire.PATH_BLOB + sha, null, mapOf("b" to "evil".toByteArray()))
        rig.settle()
        assertFalse(java.io.File(rig.blobDir("w1"), sha).exists())
        assertTrue(rig.logs.any { it == "w1: blob refused sha=$sha (bytes do not match)" })
        assertEquals(1, rig.watch().status().getInt("blobsMissing"))
    }

    /** Given a phone store reset and no room for unused blobs, when the new context references other images, then the watch keeps only the referenced blobs (content addressed: kept bytes are still the right ones). */
    @Test
    fun epochChangeKeepsOnlyReferenced() {
        val rig = rig()
        rig.budget["w1"] = 0L
        rig.newWatch("w1")
        rig.write(a, "config:w" to config)
        rig.settle()
        val before = rig.blobDir("w1").list()!!.toSet()
        rig.prefs("phone", a).edit().clear().commit()
        rig.sources.remove(a)
        rig.write(a, "config:w" to """{"version":1,"small":{"type":"image","asset":"logo"}}""")
        rig.settle()
        val after = rig.blobDir("w1").list()!!.toSet()
        assertEquals(1, after.size)
        assertTrue(before.containsAll(after))
    }

    /** Given two watches, when an image is mirrored, then the blob item is put once and both watches store it. */
    @Test
    fun twoWatchesOnePut() {
        val rig = rig("w1", "w2")
        rig.write(a, "config:w" to config)
        rig.settle()
        assertEquals(3, rig.logs.count { it.startsWith("phone: blob put") })
        assertEquals(3, stored(rig, "w1"))
        assertEquals(3, stored(rig, "w2"))
    }

    /** Given a ref whose bytes are not there yet (a url image still downloading), when mirrored, then it is left out until they are. */
    @Test
    fun missingBytesWait() {
        val rig = rig()
        rig.sourceBytes.remove("image:url:https://img.example.com/y.png|$a")
        rig.write(a, "config:w" to config)
        rig.settle()
        assertFalse("image:url:https://img.example.com/y.png" in WearWire.storedExtras(rig.store("w1", a)).blobs)
        rig.sourceBytes["image:url:https://img.example.com/y.png|$a"] = png(16, 16, 2)
        rig.phone.mirror()
        rig.settle()
        assertTrue("image:url:https://img.example.com/y.png" in WearWire.storedExtras(rig.store("w1", a)).blobs)
    }

    /** Given referenced blobs larger than the budget, when contexts keep coming, then all of them stay, none is fetched again, and the status reports the overflow. */
    @Test
    fun overBudgetReferencedBlobsAreKept() {
        val rig = rig()
        rig.budget["w1"] = 300L
        rig.newWatch("w1")
        val body = { n: Int -> ("""{"v":"""" + "x".repeat(200) + n + "\"}").toByteArray() }
        rig.sourceBytes["fetched:w|$a"] = body(1)
        rig.sourceBytes["fetched:z|$a"] = body(2)
        rig.sources[a] = mutableMapOf(
            "w" to SourceFetch.Cached(org.json.JSONObject(String(body(1))), 1000L, null),
            "z" to SourceFetch.Cached(org.json.JSONObject(String(body(2))), 1000L, null),
        )
        rig.write(a, "config:w" to """{"version":1}""", "config:z" to """{"version":1}""")
        rig.settle()
        val first = stored(rig, "w1")
        for (i in 1..5) { rig.write(a, "data:w" to """{"i":$i}"""); rig.settle() }
        assertEquals("no re-download of kept blobs", first, stored(rig, "w1"))
        assertEquals(0, rig.watch().status().getInt("blobsMissing"))
        assertTrue(rig.watch().status().getLong("blobsOverBudget") > 0)
    }

    /** Given unreferenced blobs, when collected, then referenced ones always stay, unreferenced ones stay newest first while all fit the budget, and the overflow is the referenced bytes past it. */
    @Test
    fun unreferencedBlobsAreAnLruCache() {
        val dir = java.io.File(RuntimeEnvironment.getApplication().filesDir, "lru-blobs").apply { deleteRecursively() }
        val bytes = listOf("aaaa", "bbbb", "cccc").map { it.toByteArray() }
        val shas = bytes.map { Blobs.sha256(it) }
        val store = git.s00d.widgets.wear.BlobStore(dir, 8L)
        bytes.zip(shas).forEachIndexed { i, (b, sha) -> assertTrue(store.put(sha, b)); java.io.File(dir, sha).setLastModified(1_000L * (i + 1)) }
        assertEquals(0L, store.gc(setOf(shas[0])))
        assertEquals("referenced and the newest unreferenced", setOf(shas[0], shas[2]), store.shas())
        assertEquals(4L, git.s00d.widgets.wear.BlobStore(dir, 0L).gc(setOf(shas[0])))
        assertEquals(setOf(shas[0]), store.shas())
    }

    /** Given a config whose complication icon is a url, when the phone prepares it, then the icon's url is cached (the watch blob reads the cache) and left as written; image elements get their `localPath`. */
    @Test
    fun complicationIconUrlIsCached() {
        val cfg = org.json.JSONObject("""{"version":1,"small":{"type":"image","url":"https://img.example.com/a.png"},"complication":{"text":"x","icon":{"url":"https://img.example.com/i.png","cacheTtlSec":60}}}""")
        val asked = mutableListOf<Pair<String, Long>>()
        WidgetBridgePlugin.cacheImagesInJson(cfg) { url, ttl -> asked += url to ttl; "/cache/" + url.substringAfterLast('/') }
        assertEquals(listOf("https://img.example.com/a.png" to 15 * 60 * 1000L, "https://img.example.com/i.png" to 60_000L), asked)
        assertEquals("/cache/a.png", cfg.getJSONObject("small").getString("localPath"))
        assertFalse(cfg.getJSONObject("complication").getJSONObject("icon").has("localPath"))
    }
}
