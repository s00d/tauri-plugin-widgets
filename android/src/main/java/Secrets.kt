package git.s00d.widgets

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONObject

/**
 * Widget secrets (ADR 0008 §4): AES-256-GCM under an Android Keystore key, ciphertext in
 * prefs `__tauri_widget_secrets__` as `base64(iv):base64(ciphertext)` at `<group>/<name>`
 * (also the GCM AAD, so a value moved to another key does not decrypt). Written by the app
 * (`setWidgetSecret`), read only by the source worker for a header. Never logged.
 */
internal object Secrets {
    const val PREFS = "__tauri_widget_secrets__"
    const val KEY_ALIAS = "tauri-widgets-secrets"
    private const val TOKEN_OPEN = "{{secret."
    private const val TRANSFORM = "AES/GCM/NoPadding"

    /** The AES key; tests replace it (Robolectric has no AndroidKeyStore). */
    @Volatile internal var key: () -> SecretKey = ::keystoreKey

    private fun keystoreKey(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return gen.generateKey()
    }

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    private fun slot(group: String, name: String) = "$group/$name"
    private fun b64(b: ByteArray) = Base64.encodeToString(b, Base64.NO_WRAP)

    @Synchronized
    fun put(context: Context, group: String, name: String, value: String) {
        val slot = slot(group, name)
        val cipher = Cipher.getInstance(TRANSFORM).apply { init(Cipher.ENCRYPT_MODE, key()) }
        cipher.updateAAD(slot.toByteArray())
        val ct = cipher.doFinal(value.toByteArray(Charsets.UTF_8))
        prefs(context).edit().putString(slot, "${b64(cipher.iv)}:${b64(ct)}").commit()
    }

    /** Whether one was stored. */
    @Synchronized
    fun delete(context: Context, group: String, name: String): Boolean {
        val p = prefs(context)
        val slot = slot(group, name)
        if (!p.contains(slot)) return false
        p.edit().remove(slot).commit()
        return true
    }

    /** The value, for the request that sends it only; null when missing or unreadable. */
    fun get(context: Context, group: String, name: String): String? {
        val slot = slot(group, name)
        val stored = prefs(context).getString(slot, null) ?: return null
        val parts = stored.split(':')
        if (parts.size != 2) return null
        return runCatching {
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, Base64.decode(parts[0], Base64.NO_WRAP)))
            cipher.updateAAD(slot.toByteArray())
            String(cipher.doFinal(Base64.decode(parts[1], Base64.NO_WRAP)), Charsets.UTF_8)
        }.getOrNull()
    }

    /** What [request] built. */
    sealed class Filled {
        /** Send this; [withSecret]: a header carries a secret (follow no redirects). */
        data class Request(val request: Resolve.SourceRequest, val withSecret: Boolean) : Filled()
        /** No valid `source`, a refused host, or a secret reference in the url / body. */
        object NoRequest : Filled()
        /** A referenced secret is not stored: no request, the cache stays. */
        object SecretMissing : Filled()
    }

    /**
     * The `source` request with secrets filled in — Rust `secrets::fill_source_request`: a
     * url / body naming a secret sends nothing; header templates are split at their literal
     * `{{secret.NAME}}` tokens, the pieces interpolated, the tokens replaced by the stored
     * values (an interpolated value is never taken for a reference).
     */
    fun request(config: JSONObject, ctx: Resolve.Context, lookup: (String) -> String?): Filled {
        val src = config.optJSONObject("source") ?: return Filled.NoRequest
        if (listOf("url", "body").any { (src.opt(it) as? String)?.contains(TOKEN_OPEN) == true }) return Filled.NoRequest
        val req = Resolve.sourceRequest(config, ctx) ?: return Filled.NoRequest
        var withSecret = false
        val headers = linkedMapOf<String, String>()
        val raw = src.optJSONObject("headers")
        for (k in raw?.keys()?.asSequence().orEmpty()) {
            val template = raw!!.opt(k) as? String ?: continue
            val out = StringBuilder()
            var rest = template
            while (true) {
                val open = rest.indexOf(TOKEN_OPEN)
                if (open < 0) break
                val after = rest.substring(open + TOKEN_OPEN.length)
                val close = after.indexOf("}}")
                if (close < 0) break
                out.append(Resolve.interpolate(config, ctx, rest.substring(0, open)))
                out.append(lookup(after.substring(0, close).trim()) ?: return Filled.SecretMissing)
                withSecret = true
                rest = after.substring(close + 2)
            }
            out.append(Resolve.interpolate(config, ctx, rest))
            headers[k] = out.toString()
        }
        return Filled.Request(req.copy(headers = headers), withSecret)
    }
}
