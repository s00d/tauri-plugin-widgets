package git.s00d.widgets

import android.content.Context

/** Shared storage contract keys (0.4 — no legacy `__widget_config__`). */
object WidgetStoreKeys {
    const val CONFIG_PREFIX = "config:"
    const val PENDING_ACTIONS = "pending_actions"

    /**
     * The one store lock of this process (ADR 0011 I1): every read-modify-write of a group's
     * prefs — the action queue, `state:` keys — holds it, whoever writes (tap receiver,
     * plugin, queue drain).
     */
    val STORE_LOCK = Any()

    /** Append one widget action to the group's queue (the host drains it); [instance]: the
     *  placement the tap came from (its `state:` scope), so the app can answer into it. */
    fun enqueueAction(context: android.content.Context, group: String, action: String, payload: String?, widgetId: String, instance: String? = null) {
        synchronized(STORE_LOCK) {
            val prefs = prefs(context, group)
            val raw = read(prefs, PENDING_ACTIONS) ?: "[]"
            val arr = runCatching { org.json.JSONArray(raw) }.getOrElse { org.json.JSONArray() }
            val obj = org.json.JSONObject()
            obj.put("action", action)
            if (!payload.isNullOrBlank()) obj.put("payload", payload)
            obj.put("ts", System.currentTimeMillis())
            obj.put("widgetId", widgetId)
            obj.put("group", group)
            if (!instance.isNullOrEmpty()) obj.put("instance", instance)
            arr.put(obj)
            put(prefs.edit(), PENDING_ACTIONS, arr.toString()).commit()
        }
    }
    /** Stream a queued envelope goes out on: `$state` → `"state"`, anything else → `"action"`. */
    fun streamOf(item: Any?): String =
        if (item is org.json.JSONObject && item.optString("action") == "\$state") "state" else "action"

    /**
     * Split [queue] into the envelopes whose stream is in [open] (oldest first by `ts`, equal
     * `ts` in queue order) and the rest (queue order), which stay queued (ADR 0012 core 6;
     * `tests/fixtures/pending`, the rule Rust `store::take_open` and the iOS plugin follow).
     */
    fun takePending(queue: org.json.JSONArray, open: Set<String>): Pair<org.json.JSONArray, org.json.JSONArray> {
        val taken = mutableListOf<Any?>()
        val kept = org.json.JSONArray()
        for (i in 0 until queue.length()) {
            val item = queue.opt(i)
            if (streamOf(item) in open) taken.add(item) else kept.put(item)
        }
        val oldestFirst = taken.sortedBy { (it as? org.json.JSONObject)?.optLong("ts", 0L) ?: 0L }
        return org.json.JSONArray(oldestFirst) to kept
    }

    const val META_NONCE = "__meta_nonce__"
    const val META_UPDATED_AT = "__meta_updated_at__"
    const val META_PREFS = "__tauri_widget_meta__"
    const val RECEIPTS_PREFS = "__tauri_widget_receipts__"
    const val KEY_ACTIVE_GROUP = "active_group"
    const val KEY_ACTIVE_WIDGET_ID = "active_widget_id"
    /** Meta key: the plugin's default group (`plugins.widgets.appGroup` or Rust's), stored on load. */
    const val KEY_DEFAULT_GROUP = "default_group"
    /** Manifest meta-data naming the group (on the widget receiver or `<application>`). */
    const val META_GROUP = "tauri_widget_group"
    const val KEY_REGISTERED = "registered_kinds"
    const val INSTANCE_WIDGET_ID_PREFIX = "widgetId:"
    const val INSTANCE_GROUP_PREFIX = "group:"
    /** Meta key: instance id picked in [WidgetConfigActivity] for an appWidgetId. */
    const val INSTANCE_CHOICE_PREFIX = "instanceChoice:"
    /** `instances:{widgetId}`: `[{id, title}]` choices (`setWidgetInstances`). */
    const val INSTANCES_PREFIX = "instances:"

    fun configKey(widgetId: String): String = CONFIG_PREFIX + widgetId

    /** The plain text of a group-prefs value (ADR 0015: stored as an envelope, or legacy
     *  plain); null when missing or broken. Every reader of a group's prefs goes through here. */
    fun read(prefs: android.content.SharedPreferences, key: String): String? =
        WidgetCodec.readable(prefs.getString(key, null))

    /** Store [value] under [key] as an envelope. Every writer of a group's prefs goes through here. */
    fun put(editor: android.content.SharedPreferences.Editor, key: String, value: String): android.content.SharedPreferences.Editor =
        editor.putString(key, WidgetCodec.envelope(value))

    const val DATA_PREFIX = "data:"
    /** Contract v3 local state: `state:{widgetId}` and `state:{widgetId}#{instance}`. */
    const val STATE_PREFIX = "state:"
    /** Contract v3 activity layouts stored on the device (`registerActivityTemplate`). */
    const val ACTIVITY_TEMPLATE_PREFIX = "activity-template:"

    /** Merged state: `config.state` [defaults], then `state:{id}`, then `state:{id}#{instance}`. */
    fun readState(prefs: android.content.SharedPreferences, widgetId: String, instance: String?, defaults: Any?): Any? =
        readState({ read(prefs, it) }, widgetId, instance, defaults)

    /** [readState] over any key lookup (a store snapshot, the watch's replica + overlay). */
    fun readState(get: (String) -> String?, widgetId: String, instance: String?, defaults: Any?): Any? =
        Resolve.mergeData(
            listOf(defaults) + lookupKeys(STATE_PREFIX, widgetId, instance).reversed()
                .map { Resolve.json(get(WidgetSanitizer.sanitizeKey(it))) },
        )

    /** The stored state of one scope after [patch]: shallow-merged over [stored]; a `null`
     *  value removes its key (the default shows again), as Rust `apply_state_patch` does. */
    fun nextState(stored: String?, patch: org.json.JSONObject): org.json.JSONObject {
        val base = Resolve.json(stored) as? org.json.JSONObject ?: org.json.JSONObject()
        val next = Resolve.mergeData(listOf(base, patch)) as org.json.JSONObject
        patch.keys().forEach { k -> if (patch.isNull(k)) next.remove(k) }
        return next
    }

    /**
     * Write the state of exactly this scope (the placement when [instance] is set): [patch]
     * shallow-merged over what is stored, or stored as is when [replace]. Returns the stored object.
     */
    fun writeState(
        prefs: android.content.SharedPreferences,
        widgetId: String,
        instance: String?,
        patch: org.json.JSONObject,
        replace: Boolean = false,
    ): org.json.JSONObject = synchronized(STORE_LOCK) {
        val key = WidgetSanitizer.sanitizeKey(STATE_PREFIX + scopedId(widgetId, instance))
        val next = nextState(if (replace) null else read(prefs, key), patch)
        put(prefs.edit(), key, next.toString()).commit()
        next
    }

    /** Drop the stored state of exactly this scope (`setWidgetState` with `patch: null`). */
    fun clearState(prefs: android.content.SharedPreferences, widgetId: String, instance: String?) {
        synchronized(STORE_LOCK) {
            prefs.edit().remove(WidgetSanitizer.sanitizeKey(STATE_PREFIX + scopedId(widgetId, instance))).commit()
        }
    }

    /**
     * `set` (a tap's element `set`, `setWidgetState`'s `patch`) as one read-modify-write:
     * the merged state is read, [applySet] computed and the scope written in one critical
     * section, so concurrent `$inc`s never read the same value. Returns the merged state after.
     */
    fun applySetLocked(
        prefs: android.content.SharedPreferences,
        widgetId: String,
        instance: String?,
        defaults: Any?,
        set: org.json.JSONObject,
    ): Any? = synchronized(STORE_LOCK) {
        val current = readState(prefs, widgetId, instance, defaults)
        writeState(prefs, widgetId, instance, applySet(current, set))
        readState(prefs, widgetId, instance, defaults)
    }

    /**
     * A tap as one read-modify-write: [tap]'s `set` / `action` / `payload` get their
     * `{{state.…}}` filled from the merged state right before it ([Resolve.fillTap]), then its
     * `set` (when an object with keys) is applied. A second tap before the widget redraws
     * builds on this one. Returns the filled tap (null: queued behind an action, [queueBehind])
     * and the merged state after (null: no `set`).
     */
    fun tapLocked(
        prefs: android.content.SharedPreferences,
        group: String,
        widgetId: String,
        instance: String?,
        defaults: Any?,
        tap: org.json.JSONObject,
    ): Pair<org.json.JSONObject?, Any?> = synchronized(STORE_LOCK) {
        val queue = runCatching { org.json.JSONArray(read(prefs, PENDING_ACTIONS) ?: "[]") }.getOrElse { org.json.JSONArray() }
        if (queueBehind(tap, queue, widgetId)) {
            // Behind an action the app has not taken (`tests/fixtures/tap-queue/queue-behind-action.json`):
            // the app applies it after that action, filled from the state then (`apply_widget_tap`).
            val raw = org.json.JSONObject().put("instance", instance ?: org.json.JSONObject.NULL)
            for (k in listOf("set", "action", "payload")) raw.put(k, tap.opt(k)?.takeUnless { it == "" } ?: org.json.JSONObject.NULL)
            queue.put(org.json.JSONObject().put("action", TAP_ACTION).put("payload", raw.toString())
                .put("ts", System.currentTimeMillis()).put("widgetId", widgetId).put("group", group))
            put(prefs.edit(), PENDING_ACTIONS, queue.toString()).commit()
            return@synchronized null to null
        }
        val current = readState(prefs, widgetId, instance, defaults)
        val filled = Resolve.fillTap(tap, current) as org.json.JSONObject
        val set = filled.optJSONObject("set")?.takeIf { it.length() > 0 } ?: return filled to null
        writeState(prefs, widgetId, instance, applySet(current, set))
        filled to readState(prefs, widgetId, instance, defaults)
    }

    /** Action of a queued tap: its `payload` holds the raw `set` / `action` / `payload` and `instance`. */
    const val TAP_ACTION = "\$tap"

    /** Whether [tap] waits in [queue]: it reads the state (`{{state.…}}` or `when` variants) and [queue]
     *  holds an envelope of [widgetId] the app has not taken (an action or a `$tap`; `$state` is only news). */
    private fun queueBehind(tap: org.json.JSONObject, queue: org.json.JSONArray, widgetId: String): Boolean {
        val text = tap.toString()
        if (!text.contains("{{state") && !text.contains(Resolve.VARIANTS_KEY)) return false
        return (0 until queue.length()).any { i ->
            queue.optJSONObject(i)?.let { it.optString("widgetId") == widgetId && it.optString("action") != "\$state" } == true
        }
    }

    /**
     * Element `set` against the current merged state: `"$toggle"` flips a boolean (missing →
     * `true`), `"$inc"` / `"$dec"` add / subtract 1 (missing → 0 first); `null` stays `null`
     * here and [writeState] removes the key; other values as is.
     */
    fun applySet(current: Any?, set: org.json.JSONObject): org.json.JSONObject {
        val cur = current as? org.json.JSONObject
        val out = org.json.JSONObject()
        set.keys().forEach { k ->
            val old = cur?.opt(k)
            val v = set.opt(k)
            out.put(k, when (v) {
                "\$toggle" -> if (old is Boolean) !old else true
                "\$inc", "\$dec" -> {
                    val n = (old as? Number) ?: 0
                    val d = if (v == "\$inc") 1 else -1
                    if (n is Int || n is Long) n.toLong() + d else n.toDouble() + d
                }
                else -> v
            })
        }
        return out
    }
    const val FETCHED_PREFS = "__tauri_widget_fetched__"
    /** Matches Rust `store::INSTANCE_SEPARATOR`. */
    const val INSTANCE_SEPARATOR = "#"

    /** `widgetId` or `widgetId#instance`. */
    fun scopedId(widgetId: String, instance: String?): String =
        if (instance.isNullOrEmpty()) widgetId else widgetId + INSTANCE_SEPARATOR + instance

    /** Placement's own key first, then the widget's (Rust `store::lookup_keys`). */
    fun lookupKeys(prefix: String, widgetId: String, instance: String?): List<String> =
        if (instance.isNullOrEmpty()) listOf(prefix + widgetId)
        else listOf(prefix + scopedId(widgetId, instance), prefix + widgetId)

    /** `w#7` → (`w`, `7`); `w` → (`w`, null). */
    fun splitScoped(id: String): Pair<String, String?> {
        val i = id.indexOf(INSTANCE_SEPARATOR)
        return if (i < 0) id to null else id.substring(0, i) to id.substring(i + 1).ifEmpty { null }
    }

    fun isConfigKey(key: String): Boolean = key.startsWith(CONFIG_PREFIX)

    fun instanceWidgetIdKey(appWidgetId: Int): String = INSTANCE_WIDGET_ID_PREFIX + appWidgetId

    fun instanceGroupKey(appWidgetId: Int): String = INSTANCE_GROUP_PREFIX + appWidgetId

    fun hasAnyConfig(prefs: android.content.SharedPreferences): Boolean {
        return prefs.all.keys.any { isConfigKey(it) }
    }

    fun metaPrefs(context: Context) =
        context.getSharedPreferences(META_PREFS, Context.MODE_PRIVATE)

    /** Meta key of the group registry (ADR 0014): a JSON array of every group opened for writing. */
    const val KEY_GROUPS = "__groups__"

    /** Opens [group] for writing and records it in the registry. Every writer of a group's prefs
     *  goes through here, so the Wear mirror knows every group (prefs files are not listable). */
    fun prefs(ctx: Context, group: String): android.content.SharedPreferences {
        val meta = metaPrefs(ctx)
        if (group !in groupsOf(meta)) {
            synchronized(STORE_LOCK) {
                val now = groupsOf(meta)
                if (group !in now) meta.edit().putString(KEY_GROUPS, org.json.JSONArray((now + group).sorted()).toString()).commit()
            }
        }
        return ctx.getSharedPreferences(group, Context.MODE_PRIVATE)
    }

    /** The registry, sorted. */
    fun groups(ctx: Context): List<String> = groupsOf(metaPrefs(ctx)).sorted()

    private fun groupsOf(meta: android.content.SharedPreferences): Set<String> {
        val a = runCatching { org.json.JSONArray(meta.getString(KEY_GROUPS, "[]")) }.getOrElse { org.json.JSONArray() }
        return (0 until a.length()).mapNotNull { a.opt(it) as? String }.toSet()
    }

    /** Calls [l] after the registry changed. Returns the unregister; the caller keeps it (prefs
     *  hold listeners weakly, the returned function holds this one). */
    fun onGroupsChanged(ctx: Context, l: () -> Unit): () -> Unit {
        val meta = metaPrefs(ctx)
        val listener = android.content.SharedPreferences.OnSharedPreferenceChangeListener { _, key -> if (key == KEY_GROUPS) l() }
        meta.registerOnSharedPreferenceChangeListener(listener)
        return { meta.unregisterOnSharedPreferenceChangeListener(listener) }
    }

    /**
     * One read-modify-write of a group's string keys under [STORE_LOCK]: [change] edits a
     * snapshot of stored forms (read with [text], written with [putText]; a value it moves
     * keeps its bytes) and returns whether it changed anything; then the meta nonce is bumped
     * ([bumpMeta]) and only the keys that differ are written, in one commit. Non-string
     * entries are left as they are. Returns whether it wrote.
     */
    fun updateLocked(prefs: android.content.SharedPreferences, change: (MutableMap<String, String>) -> Boolean): Boolean =
        synchronized(STORE_LOCK) {
            val before = prefs.all.mapNotNull { (k, v) -> (v as? String)?.let { k to it } }.toMap()
            val map = before.toMutableMap()
            if (!change(map)) return@synchronized false
            bumpMeta(map)
            val ed = prefs.edit()
            before.keys.filter { it !in map }.forEach { ed.remove(it) }
            map.forEach { (k, v) -> if (before[k] != v) ed.putString(k, v) }
            ed.commit()
            true
        }

    /** The store's change stamp: [META_NONCE] + 1 and [META_UPDATED_AT] (what every writer bumps). */
    fun bumpMeta(map: MutableMap<String, String>, nowMs: Long = System.currentTimeMillis()) {
        map.putText(META_NONCE, ((map.text(META_NONCE)?.toLongOrNull() ?: 0L) + 1L).toString())
        map.putText(META_UPDATED_AT, nowMs.toString())
    }

    fun mappedWidgetId(context: Context, appWidgetId: Int): String? {
        if (appWidgetId < 0) return null
        return metaPrefs(context).getString(instanceWidgetIdKey(appWidgetId), null)
    }

    fun mappedGroup(context: Context, appWidgetId: Int): String? {
        if (appWidgetId < 0) return null
        return metaPrefs(context).getString(instanceGroupKey(appWidgetId), null)
    }

    /** Bind an AppWidget instance to a logical widgetId (+ group). */
    fun bindInstance(context: Context, appWidgetId: Int, widgetId: String, group: String?) {
        if (appWidgetId < 0 || widgetId.isBlank()) return
        val ed = metaPrefs(context).edit()
            .putString(instanceWidgetIdKey(appWidgetId), widgetId)
        if (!group.isNullOrBlank()) {
            ed.putString(instanceGroupKey(appWidgetId), group)
        }
        ed.apply()
    }

    /** Clear binding when an AppWidgetId is deleted / recycled. */
    fun clearInstance(context: Context, appWidgetId: Int) {
        if (appWidgetId < 0) return
        metaPrefs(context).edit()
            .remove(instanceWidgetIdKey(appWidgetId))
            .remove(instanceGroupKey(appWidgetId))
            .remove(INSTANCE_CHOICE_PREFIX + appWidgetId)
            .apply()
    }

    /**
     * Backup restore renumbered placements (`onRestored`): move every appWidgetId-keyed entry —
     * `widgetId:` / `group:` / `instanceChoice:` and the group's `config:` / `data:` / `state:`
     * `{widgetId}#{appWidgetId}` — from each old id to its new one. All entries are read before
     * any is written, so overlapping old / new ranges never overwrite one another.
     */
    fun migrateIds(context: Context, oldIds: IntArray, newIds: IntArray) = synchronized(STORE_LOCK) {
        val moves = oldIds.zip(newIds).filter { (o, n) -> o >= 0 && n >= 0 && o != n }
        if (moves.isEmpty()) return@synchronized
        val meta = metaPrefs(context)
        val metaKeys = listOf(INSTANCE_WIDGET_ID_PREFIX, INSTANCE_GROUP_PREFIX, INSTANCE_CHOICE_PREFIX)
        val metaVals = moves.map { (o, _) -> metaKeys.map { meta.getString(it + o, null) } }
        // Per-placement keys in the placement's group, read with the old binding.
        val scoped = listOf(CONFIG_PREFIX, DATA_PREFIX, STATE_PREFIX)
        val groupVals = moves.map { (o, _) ->
            val widgetId = resolveWidgetId(context, o)
            val prefs = prefs(context, resolveGroup(context, o))
            Triple(prefs, widgetId, scoped.map { prefs.getString(WidgetSanitizer.sanitizeKey(it + scopedId(widgetId, o.toString())), null) })
        }
        val ed = meta.edit()
        moves.forEach { (o, _) -> metaKeys.forEach { ed.remove(it + o) } }
        moves.forEachIndexed { i, (_, n) -> metaKeys.zip(metaVals[i]).forEach { (k, v) -> if (v != null) ed.putString(k + n, v) } }
        ed.commit()
        val editors = mutableMapOf<android.content.SharedPreferences, android.content.SharedPreferences.Editor>()
        moves.forEachIndexed { i, (o, _) ->
            val (prefs, widgetId, _) = groupVals[i]
            val e = editors.getOrPut(prefs) { prefs.edit() }
            scoped.forEach { e.remove(WidgetSanitizer.sanitizeKey(it + scopedId(widgetId, o.toString()))) }
        }
        moves.forEachIndexed { i, (_, n) ->
            val (prefs, widgetId, vals) = groupVals[i]
            val e = editors.getValue(prefs)
            scoped.zip(vals).forEach { (k, v) -> if (v != null) e.putString(WidgetSanitizer.sanitizeKey(k + scopedId(widgetId, n.toString())), v) }
        }
        editors.values.forEach { it.commit() }
    }

    fun setPlacementInstance(context: Context, appWidgetId: Int, instance: String) {
        if (appWidgetId < 0 || instance.isEmpty()) return
        metaPrefs(context).edit().putString(INSTANCE_CHOICE_PREFIX + appWidgetId, instance).commit()
    }

    /** Instance id of a placement: the configured choice, else the appWidgetId; null when unplaced. */
    fun placementInstance(context: Context, appWidgetId: Int): String? {
        if (appWidgetId < 0) return null
        return metaPrefs(context).getString(INSTANCE_CHOICE_PREFIX + appWidgetId, null) ?: appWidgetId.toString()
    }

    /**
     * Rust's default group `group.<identifier>` (`WidgetsPluginConfig::with_defaults`): Tauri's
     * Android package is the identifier with `-` as `_`, and identifiers have no `_`.
     */
    fun defaultGroup(packageName: String): String = "group." + packageName.replace('_', '-')

    /**
     * The group a placement / cold path reads: its mapped group, the app's active one, then
     * `tauri_widget_group` meta-data (receiver, else `<application>`), the plugin's default
     * group (`plugins.widgets.appGroup` once the plugin loaded, else [defaultGroup]), then the
     * legacy package-name stores; the first with a config, else the first candidate.
     */
    fun resolveGroup(context: Context, appWidgetId: Int = -1): String {
        mappedGroup(context, appWidgetId)?.takeIf { it.isNotBlank() }?.let { mapped ->
            val prefs = context.getSharedPreferences(mapped, Context.MODE_PRIVATE)
            if (hasAnyConfig(prefs)) return mapped
        }

        val active = metaPrefs(context).getString(KEY_ACTIVE_GROUP, null)
        if (!active.isNullOrBlank()) {
            val activePrefs = context.getSharedPreferences(active, Context.MODE_PRIVATE)
            if (hasAnyConfig(activePrefs)) return active
        }

        val packageName = context.packageName
        val pm = context.packageManager
        val receiverGroup = runCatching {
            pm.getReceiverInfo(
                android.content.ComponentName(context, "git.s00d.widgets.TauriGlanceWidgetReceiver"),
                android.content.pm.PackageManager.GET_META_DATA,
            ).metaData?.getString(META_GROUP)
        }.getOrNull()
        val appGroup = runCatching {
            pm.getApplicationInfo(packageName, android.content.pm.PackageManager.GET_META_DATA).metaData?.getString(META_GROUP)
        }.getOrNull()
        val candidates = listOfNotNull(
            receiverGroup?.takeIf { it.isNotBlank() },
            appGroup?.takeIf { it.isNotBlank() },
            metaPrefs(context).getString(KEY_DEFAULT_GROUP, null)?.takeIf { it.isNotBlank() },
            defaultGroup(packageName),
            packageName,
            "group.$packageName",
            packageName.replace('_', '-'),
        ).distinct()
        for (group in candidates) {
            val prefs = context.getSharedPreferences(group, Context.MODE_PRIVATE)
            if (hasAnyConfig(prefs)) return group
        }
        return candidates.first()
    }

    fun resolveWidgetId(context: Context, appWidgetId: Int = -1): String {
        mappedWidgetId(context, appWidgetId)?.takeIf { it.isNotBlank() }?.let { return it }
        return metaPrefs(context).getString(KEY_ACTIVE_WIDGET_ID, null) ?: "default"
    }
}
