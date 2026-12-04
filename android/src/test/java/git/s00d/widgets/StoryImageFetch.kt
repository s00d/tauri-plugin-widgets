package git.s00d.widgets

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.fail
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.net.ServerSocket
import kotlin.concurrent.thread

/** `fetchImage` (the plugin's download for `preloadImages` `url` on Android): `ImageStore.download`
 *  against a loopback server that answers each request with the next canned reply. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryImageFetch {
    private class Reply(val status: Int, val type: String?, val body: ByteArray)

    /** Serves [replies] in order, one per connection; returns the base URL. */
    private fun serve(vararg replies: Reply): String {
        val server = ServerSocket(0)
        thread(isDaemon = true) {
            server.use {
                for (r in replies) {
                    it.accept().use { s ->
                        val input = s.getInputStream().bufferedReader()
                        while (input.readLine()?.isNotEmpty() == true) Unit // request head
                        val head = buildString {
                            append("HTTP/1.1 ${r.status} X\r\n")
                            r.type?.let { t -> append("Content-Type: $t\r\n") }
                            append("Content-Length: ${r.body.size}\r\nConnection: close\r\n\r\n")
                        }
                        s.getOutputStream().apply { write(head.toByteArray()); write(r.body); flush() }
                    }
                }
            }
        }
        return "http://127.0.0.1:${server.localPort}/img"
    }

    private fun failure(url: String, max: Long): String = try {
        ImageStore.download(url, max)
        fail("expected a failure"); ""
    } catch (e: ImageStore.Failure) {
        e.kind
    }

    /** Given a server answering a PNG, a 404, an oversized PNG, an HTML page, an image with no
     *  type and one as octet-stream, when each is fetched, then the bytes come back, or the
     *  failure kind the core maps: fetch-failed, too-large, not-an-image; an untyped or generic
     *  binary body is returned for the core to sniff. A non-http url is invalid-source. */
    @Test
    fun downloadAnswersBytesOrTheFailureKind() {
        val png = byteArrayOf(0x89.toByte(), 'P'.code.toByte(), 'N'.code.toByte(), 'G'.code.toByte(), 1, 2, 3)
        val url = serve(
            Reply(200, "image/png", png),
            Reply(404, "image/png", png),
            Reply(200, "image/png", ByteArray(64)),
            Reply(200, "text/html; charset=utf-8", "<html></html>".toByteArray()),
            Reply(200, null, png),
            Reply(200, "application/octet-stream", png),
        )
        assertArrayEquals(png, ImageStore.download(url, 1024))
        assertEquals("fetch-failed", failure(url, 1024))
        assertEquals("too-large", failure(url, 32))
        assertEquals("not-an-image", failure(url, 1024))
        assertArrayEquals(png, ImageStore.download(url, 1024))
        assertArrayEquals(png, ImageStore.download(url, 1024))
        assertEquals("invalid-source", failure("ftp://127.0.0.1/x", 1024))
    }
}
