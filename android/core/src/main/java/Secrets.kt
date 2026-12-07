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
import org.json.JSONArray
import org.json.JSONObject

/**
 * Widget secrets (ADR 0008 §4): AES-256-GCM under an Android Keystore key, ciphertext in
 * prefs `__tauri_widget_secrets__` as `base64(iv):base64(ciphertext)` at `<group>/<name>`
 * (also the GCM AAD, so a value moved to another key does not decrypt). Written by the app
 * (`setWidgetSecret`), read only by the source worker for a header. Never logged.
 */
object Secrets {
    const val PREFS = "__tauri_widget_secrets__"
    const val KEY_ALIAS = "tauri-widgets-secrets"
    private const val TOKEN_OPEN = "{{secret."
    /** Prefs key of the app's `plugins.widgets.secretHosts` (JSON array). No `/`: no secret slot. */
    const val HOSTS_KEY = ".secretHosts"
    /** Prefs key of the package's `lastUpdateTime` when [HOSTS_KEY] was written. */
    const val HOSTS_STAMP_KEY = ".secretHostsStamp"
    /** Prefs key of the watch's `secretHosts` as the phone sent them (ADR 0014 §6.3): not
     *  stamped with the watch's install, whose updates do not change the phone's list. */
    const val MIRRORED_HOSTS_KEY = ".mirroredSecretHosts"
    private const val TRANSFORM = "AES/GCM/NoPadding"
    /** Prefs key prefix of a group's random revision id ([rev]). No `/`: no secret slot. */
    private const val REV_PREFIX = ".rev:"
    /** Prefs key of the persisted `watchSecrets` opt-in. */
    const val WATCH_KEY = ".watchSecrets"

    /** The AES key; tests replace it (Robolectric has no AndroidKeyStore). */
    @Volatile var key: () -> SecretKey = ::keystoreKey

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
        prefs(context).edit().putString(slot, "${b64(cipher.iv)}:${b64(ct)}").also { rotate(it, group) }.commit()
    }

    /** Whether one was stored. */
    @Synchronized
    fun delete(context: Context, group: String, name: String): Boolean {
        val p = prefs(context)
        val slot = slot(group, name)
        if (!p.contains(slot)) return false
        p.edit().remove(slot).also { rotate(it, group) }.commit()
        return true
    }

    private fun rotate(edit: android.content.SharedPreferences.Editor, group: String) {
        edit.putString(REV_PREFIX + group, java.util.UUID.randomUUID().toString())
    }

    /**
     * The group's secrets revision for the Wear OS watch (ADR 0014 §6.3): moves with every
     * set / delete of one of its secrets and with the `secretHosts` list; null before the
     * group's first secret. Names no secret and carries no value.
     */
    fun rev(context: Context, group: String): String? {
        val r = prefs(context).getString(REV_PREFIX + group, null) ?: return null
        val text = r + "\n" + hosts(context).joinToString("\n")
        return java.security.MessageDigest.getInstance("SHA-256").digest(text.toByteArray())
            .take(8).joinToString("") { "%02x".format(it) }
    }

    /** `plugins.widgets.watchSecrets` as the plugin's load persists it (default false, opt-in). */
    fun setWatchEnabled(context: Context, on: Boolean) {
        prefs(context).edit().putBoolean(WATCH_KEY, on).commit()
    }

    fun watchEnabled(context: Context): Boolean = prefs(context).getBoolean(WATCH_KEY, false)

    /** The names stored for [group], sorted (never the values). */
    fun names(context: Context, group: String): List<String> =
        prefs(context).all.keys.filter { it.startsWith("$group/") }.map { it.removePrefix("$group/") }.sorted()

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

    /** When this package was last installed or updated: an update may ship another list. */
    private fun installStamp(context: Context): Long =
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).lastUpdateTime }.getOrDefault(-1L)

    /** Store the app's `plugins.widgets.secretHosts` (the plugin's load, from tauri.conf only:
     *  JavaScript has no way to it), stamped with the install. Empty: removed, so secrets are
     *  sent nowhere. */
    @Synchronized
    fun setHosts(context: Context, hosts: List<String>) {
        val edit = prefs(context).edit()
        if (hosts.isEmpty()) {
            edit.remove(HOSTS_KEY).remove(HOSTS_STAMP_KEY)
        } else {
            edit.putString(HOSTS_KEY, JSONArray(hosts).toString()).putLong(HOSTS_STAMP_KEY, installStamp(context))
        }
        edit.commit()
    }

    /** The stored `secretHosts`; empty when none, or when they were stored before the app
     *  was last updated (the new build's list is unknown until the app runs once). */
    fun hosts(context: Context): List<String> {
        val p = prefs(context)
        if (p.getLong(HOSTS_STAMP_KEY, Long.MIN_VALUE) != installStamp(context)) return emptyList()
        val a = runCatching { JSONArray(p.getString(HOSTS_KEY, null) ?: "[]") }.getOrNull()
            ?: return emptyList()
        return (0 until a.length()).mapNotNull { a.opt(it) as? String }
    }

    /** The watch: store the `secretHosts` of the phone's secrets reply (empty: removed). */
    @Synchronized
    fun setMirroredHosts(context: Context, hosts: List<String>) {
        val edit = prefs(context).edit()
        if (hosts.isEmpty()) edit.remove(MIRRORED_HOSTS_KEY) else edit.putString(MIRRORED_HOSTS_KEY, JSONArray(hosts).toString())
        edit.commit()
    }

    /** The watch: the phone's `secretHosts` last pulled; empty when none. A watch app update
     *  keeps them (the phone's list is the authority; a change there moves the secrets rev). */
    fun mirroredHosts(context: Context): List<String> {
        val a = runCatching { JSONArray(prefs(context).getString(MIRRORED_HOSTS_KEY, null) ?: "[]") }.getOrNull()
            ?: return emptyList()
        return (0 until a.length()).mapNotNull { a.opt(it) as? String }
    }

    /**
     * The host of a source url as every port reads it (Rust `secrets::source_host`): the
     * authority after `://` up to `/ ? #`, without the port, lowercased; null with a
     * backslash anywhere in the url (parsers disagree on `listed\@other`), user info (`@`)
     * or any character but ASCII letters, digits, `.` and `-` in the host. Checked on the
     * string, before any URL parsing.
     */
    fun sourceHost(url: String): String? {
        if ('\\' in url) return null
        val i = url.indexOf("://")
        if (i < 0) return null
        val rest = url.substring(i + 3)
        val end = rest.indexOfAny(charArrayOf('/', '?', '#')).let { if (it < 0) rest.length else it }
        val authority = rest.substring(0, end)
        if ('@' in authority) return null
        val host = authority.substringBefore(':')
        val ok = host.isNotEmpty() &&
            host.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it == '.' || it == '-' }
        return if (ok) host.lowercase() else null
    }

    /** Whether [hosts] lists [host]: an exact name, or `*.domain` for any subdomain of it
     *  (not the domain itself). Case-insensitive. */
    fun hostListed(host: String, hosts: List<String>): Boolean = hosts.any { raw ->
        val e = raw.trim().lowercase()
        if (e.startsWith("*.")) {
            val suffix = e.substring(1)
            suffix.length > 1 && host.length > suffix.length && host.endsWith(suffix)
        } else {
            e.isNotEmpty() && host == e
        }
    }

    /** Rust `secrets::validate_name`: `[A-Za-z0-9_]{1,64}`. A reference to any other name is
     *  never looked up (the `.secretHosts` item is no secret). */
    fun validName(name: String): Boolean = name.length in 1..64 &&
        name.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it == '_' }

    /** A header name or value with a control character (below 0x20, or 0x7F). */
    private fun hasControl(s: String) = s.any { it < ' ' || it == '\u007F' }

    /** What [request] built. */
    sealed class Filled {
        /** Send this; [withSecret]: a header carries a secret (follow no redirects). */
        data class Request(val request: Resolve.SourceRequest, val withSecret: Boolean) : Filled()
        /** No valid `source`, a refused host, or a secret reference in the url / body. */
        object NoRequest : Filled()
        /** A referenced secret is not stored: no request, the cache stays. */
        object SecretMissing : Filled()
        /** A header names a secret but the source host is not in `secretHosts`: no request,
         *  no secret read, the cache stays. */
        object SecretHostNotAllowed : Filled()
    }

    /**
     * The `source` request with secrets filled in — Rust `secrets::fill_source_request`: a
     * url / body naming a secret sends nothing; header templates are split at their literal
     * `{{secret.NAME}}` tokens, the pieces interpolated, the tokens replaced by the stored
     * values (an interpolated value is never taken for a reference). A secret goes only to a
     * host [hosts] lists (checked before any lookup); a filled header with a control
     * character sends nothing.
     */
    fun request(config: JSONObject, ctx: Resolve.Context, hosts: List<String>, lookup: (String) -> String?): Filled {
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
                if (!withSecret && sourceHost(req.url)?.let { hostListed(it, hosts) } != true) {
                    return Filled.SecretHostNotAllowed
                }
                val name = after.substring(0, close).trim()
                if (!validName(name)) return Filled.SecretMissing
                out.append(lookup(name) ?: return Filled.SecretMissing)
                withSecret = true
                rest = after.substring(close + 2)
            }
            out.append(Resolve.interpolate(config, ctx, rest))
            headers[k] = out.toString()
        }
        if (headers.any { (k, v) -> hasControl(k) || hasControl(v) }) return Filled.NoRequest
        return Filled.Request(req.copy(headers = headers), withSecret)
    }
}
