package git.s00d.widgets

import android.app.AlarmManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Handler
import android.os.Looper
import java.util.Collections
import androidx.glance.appwidget.updateAll
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import org.json.JSONObject

/**
 * Redraws widgets when the app is closed: at the next scheduled `entries[].at` and when a
 * `source` is due, and when a countdown `timer` ends. One alarm for all placements (the
 * earliest wins; every redraw schedules the next one); exact only where no permission is
 * needed or the app holds it.
 */
object WidgetScheduler {
    private const val PREFS = "__tauri_widget_schedule__"
    private const val KEY_NEXT = "next_at"

    /** Earliest time this config needs a redraw after `now`, or null. */
    fun nextWakeMs(config: JSONObject, fetchedTs: Long?, now: Long, refreshMinutes: Int?): Long? {
        val entry = Resolve.nextChangeMs(config, now)
        val source = refreshMinutes?.let { (fetchedTs ?: now) + it * 60_000L }?.let { if (it <= now) now + 60_000L else it }
        return listOfNotNull(entry, source).minOrNull()
    }

    fun scheduleFor(context: Context, configRaw: String?, fetchedTs: Long?, instance: String?) {
        val config = Resolve.json(configRaw) as? JSONObject ?: return
        val now = System.currentTimeMillis()
        val refresh = Resolve.sourceRequest(config, Resolve.Context(now, currentLocaleTag(context), instance))?.refreshMinutes
        val at = nextWakeMs(config, fetchedTs, now, refresh) ?: return
        schedule(context, at)
    }

    private val main by lazy { Handler(Looper.getMainLooper()) }
    private val posted: MutableSet<Long> = Collections.synchronizedSet(HashSet())

    /** What an in-process redraw does (a seam for tests): the same as the alarm. */
    internal var redraw: (Context) -> Unit = { it.sendBroadcast(Intent(it, WidgetTickReceiver::class.java)) }

    /**
     * Redraw at [atMs] on time: a main-thread timer while this process lives (alarms without
     * the exact-alarm permission run up to minutes late), and the alarm for when it is gone.
     */
    fun redrawAt(context: Context, atMs: Long) {
        schedule(context, atMs)
        val delay = atMs - System.currentTimeMillis()
        if (delay <= 0 || !posted.add(atMs)) return
        val app = context.applicationContext
        main.postDelayed({ posted.remove(atMs); cancel(app, atMs); redraw(app) }, delay)
    }

    /** The alarm for [atMs], when it is the pending one: the in-process redraw did its work. */
    private fun cancel(context: Context, atMs: Long) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (prefs.getLong(KEY_NEXT, 0L) != atMs) return
        val pi = PendingIntent.getBroadcast(
            context, 0, Intent(context, WidgetTickReceiver::class.java),
            PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE,
        ) ?: return
        (context.getSystemService(Context.ALARM_SERVICE) as? AlarmManager)?.cancel(pi)
        prefs.edit().remove(KEY_NEXT).apply()
    }

    /** Keep the earliest pending wake-up; a later one never replaces an earlier one. */
    fun schedule(context: Context, atMs: Long) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val pending = prefs.getLong(KEY_NEXT, 0L)
        val now = System.currentTimeMillis()
        val intent = Intent(context, WidgetTickReceiver::class.java)
        // A reboot / force-stop drops alarms but not prefs: trust next_at only while the alarm exists.
        val alive = PendingIntent.getBroadcast(
            context, 0, intent, PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE,
        ) != null
        if (alive && pending in (now + 1) until atMs) return
        prefs.edit().putLong(KEY_NEXT, atMs).apply()
        val am = context.getSystemService(Context.ALARM_SERVICE) as? AlarmManager ?: return
        val pi = PendingIntent.getBroadcast(
            context, 0, intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        // Exact where the app may (a countdown ends on time); else inexact, which may run late.
        if (Build.VERSION.SDK_INT < 31 || am.canScheduleExactAlarms()) {
            am.setExactAndAllowWhileIdle(AlarmManager.RTC, atMs, pi) // minSdk 23
        } else {
            am.setAndAllowWhileIdle(AlarmManager.RTC, atMs, pi)
        }
    }

    /**
     * Next wake for every bound placement, computed here rather than in `provideGlance`: a tick
     * that lands in a live Glance session only recomposes, so the chain would stop there.
     */
    fun rescheduleAll(context: Context) {
        val ids = WidgetReceivers.ids(context)
        for (id in ids) {
            val p = Placement.read(context, id)
            scheduleFor(context, p.configRaw, SourceFetch.read(context, p.scopedId).attempt, p.instance)
        }
    }

    internal fun clear(context: Context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().remove(KEY_NEXT).apply()
    }
}

/** Alarm target: schedule the next wake, then redraw every Tauri widget. */
class WidgetTickReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val pending = goAsync()
        WidgetScheduler.clear(context)
        WidgetScheduler.rescheduleAll(context)
        CoroutineScope(Dispatchers.Default).launch {
            try {
                // A running Glance session recomposes only on a state change.
                bumpWidgetNonces(context)
                TauriGlanceWidget().updateAll(context)
            } finally {
                pending.finish()
            }
        }
    }
}
