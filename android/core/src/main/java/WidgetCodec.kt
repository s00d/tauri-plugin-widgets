package git.s00d.widgets

import org.json.JSONObject
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.util.concurrent.atomic.AtomicInteger
import java.util.zip.Deflater
import java.util.zip.Inflater

/**
 * The one stored-value format (ADR 0015; Rust `codec`, Swift `TauriCodec`): every value
 * written to a group's prefs or sent (Wear mirror, activity content state) is
 * `{"n":<UTF-8 byte length>,"z":"<standard base64 of raw deflate>"}`. A value that is not
 * envelope-shaped is legacy plain text (0.8.0 stores) and reads as is; an envelope-shaped
 * value that does not decode is broken. Held to `tests/fixtures/codec/vectors.json`.
 */
object WidgetCodec {
    sealed class Unpacked {
        data class Plain(val text: String) : Unpacked()
        data class Inflated(val text: String) : Unpacked()
        data class Broken(val why: String) : Unpacked()
    }

    class BrokenValue(why: String) : IllegalArgumentException(why)

    private val counter = AtomicInteger()

    /** Envelopes decoded by this process (test support: the lazy-decode stories). */
    val inflations: Int get() = counter.get()

    /** The envelope of [text]; throws when it is over [max] bytes (a writer refuses, it never truncates). */
    fun pack(text: String, max: Int = WireLimits.MAX_STORED_VALUE_BYTES): String {
        val n = text.toByteArray(Charsets.UTF_8).size
        if (n > max) throw IllegalArgumentException("value is $n bytes; the limit is $max")
        return envelope(text)
    }

    /** The envelope of [text], unchecked (a caller's text is known to be small). */
    fun envelope(text: String): String {
        val src = text.toByteArray(Charsets.UTF_8)
        val d = Deflater(Deflater.BEST_COMPRESSION, true)
        val out = java.io.ByteArrayOutputStream(src.size / 2 + 16)
        try {
            d.setInput(src)
            d.finish()
            val buf = ByteArray(8192)
            while (!d.finished()) out.write(buf, 0, d.deflate(buf))
        } finally {
            d.end()
        }
        val z = android.util.Base64.encodeToString(out.toByteArray(), android.util.Base64.NO_WRAP)
        return "{\"n\":${src.size},\"z\":\"$z\"}"
    }

    /** Read a stored value: plain when it is not an object with exactly the keys `n` and `z`,
     *  else the envelope decoded with `n` at most [max]. */
    fun unpack(stored: String, max: Int = WireLimits.MAX_STORED_VALUE_BYTES): Unpacked {
        if (!stored.trimStart().startsWith("{")) return Unpacked.Plain(stored)
        // One JSON value and nothing after it, as the other ports' parsers require.
        // ponytail: org.json still takes single quotes / bare keys; no port writes those.
        val obj = runCatching {
            val t = org.json.JSONTokener(stored)
            (t.nextValue() as? JSONObject)?.takeIf { t.nextClean() == '\u0000' }
        }.getOrNull() ?: return Unpacked.Plain(stored)
        if (obj.length() != 2 || !obj.has("n") || !obj.has("z")) return Unpacked.Plain(stored)
        counter.incrementAndGet()
        val nv = obj.opt("n")
        val z = obj.opt("z") as? String
        if ((nv !is Int && nv !is Long) || z == null) return Unpacked.Broken("n must be a byte count and z a string")
        val n = (nv as Number).toLong()
        if (n < 0 || n > max) return Unpacked.Broken("n is over the limit")
        val deflated = runCatching { android.util.Base64.decode(z, android.util.Base64.NO_WRAP) }.getOrNull()
            ?: return Unpacked.Broken("z is not base64")
        val inflater = Inflater(true)
        try {
            // `nowrap` wants one dummy byte after the stream (Inflater docs).
            inflater.setInput(deflated + 0.toByte())
            // One byte over `n`: an output that fills it is longer than `n`.
            val out = ByteArray(n.toInt() + 1)
            var len = 0
            while (len < out.size && !inflater.finished()) {
                val got = runCatching { inflater.inflate(out, len, out.size - len) }.getOrNull()
                    ?: return Unpacked.Broken("z is not raw deflate")
                if (got == 0) break
                len += got
            }
            if (len.toLong() != n || !inflater.finished()) return Unpacked.Broken("z inflates to another length than n")
            val text = try {
                Charsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(out, 0, len)).toString()
            } catch (_: CharacterCodingException) {
                return Unpacked.Broken("not UTF-8")
            }
            return Unpacked.Inflated(text)
        } finally {
            inflater.end()
        }
    }

    /** The text of a stored value; throws [BrokenValue] for a broken envelope. */
    fun text(stored: String, max: Int = WireLimits.MAX_STORED_VALUE_BYTES): String =
        when (val u = unpack(stored, max)) {
            is Unpacked.Plain -> u.text
            is Unpacked.Inflated -> u.text
            is Unpacked.Broken -> throw BrokenValue("stored value: ${u.why}")
        }

    /** A renderer's read: null (logged) for a broken envelope, which then draws like a value
     *  that does not parse; there is no caller to return the error to. */
    fun readable(stored: String?, max: Int = WireLimits.MAX_STORED_VALUE_BYTES): String? {
        stored ?: return null
        return try {
            text(stored, max)
        } catch (e: BrokenValue) {
            runCatching { android.util.Log.w("WidgetCodec", "unreadable ${e.message}") }
            null
        }
    }
}

/** The plain text under [key] of a stored map (nil when missing or broken). */
fun Map<String, String>.text(key: String): String? = WidgetCodec.readable(this[key])

/** Store [text] under [key] as an envelope (null removes it). */
fun MutableMap<String, String>.putText(key: String, text: String?) {
    if (text == null) remove(key) else this[key] = WidgetCodec.envelope(text)
}
