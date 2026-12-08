package git.s00d.widgets

import android.icu.text.RelativeDateTimeFormatter
import java.text.DateFormat
import java.text.ParsePosition
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

// Date and timer text shared by the phone widget and the watch (ADR 0014, core).

/** `date` element text: `time` / `date` in the device locale, `relative` and `offset` as a
 *  localized relative span, `timer` the elapsed `HH:mm:ss` either side of the date (the
 *  desktop renderer's rules). */
fun formatDateValue(raw: String, style: String, now: Long = System.currentTimeMillis(), locale: Locale = Locale.getDefault()): String {
    val date = parseIsoDate(raw) ?: return raw
    return when (style.lowercase(Locale.US)) {
        "time" -> DateFormat.getTimeInstance(DateFormat.SHORT, locale).format(date)
        "relative", "offset" -> formatRelativeSpan(date.time - now, locale)
        "timer" -> formatDuration(kotlin.math.abs(date.time - now))
        else -> DateFormat.getDateInstance(DateFormat.MEDIUM, locale).format(date)
    }
}

/** The largest whole unit of [diffMs] (30 d months, 365 d years), localized: `in 2 hours`, `3 days ago`. */
fun formatRelativeSpan(diffMs: Long, locale: Locale = Locale.getDefault()): String {
    val abs = kotlin.math.abs(diffMs)
    val sec = abs / 1000
    val min = sec / 60
    val hr = min / 60
    val day = hr / 24
    val mon = day / 30
    val yr = day / 365
    val (n, unit) = when {
        yr >= 1L -> yr to RelativeDateTimeFormatter.RelativeUnit.YEARS
        mon >= 1L -> mon to RelativeDateTimeFormatter.RelativeUnit.MONTHS
        day >= 1L -> day to RelativeDateTimeFormatter.RelativeUnit.DAYS
        hr >= 1L -> hr to RelativeDateTimeFormatter.RelativeUnit.HOURS
        min >= 1L -> min to RelativeDateTimeFormatter.RelativeUnit.MINUTES
        else -> sec to RelativeDateTimeFormatter.RelativeUnit.SECONDS
    }
    val direction = if (diffMs < 0) RelativeDateTimeFormatter.Direction.LAST else RelativeDateTimeFormatter.Direction.NEXT
    return RelativeDateTimeFormatter.getInstance(locale).format(n.toDouble(), direction, unit)
}

/** `timer` element text: down = time left to the date (zero once it passed), up = time since it. */
fun formatTimerValue(raw: String, counting: String, now: Long = System.currentTimeMillis()): String {
    val date = parseIsoDate(raw) ?: return raw
    val diff = if (counting.equals("up", true)) now - date.time else (date.time - now).coerceAtLeast(0)
    return formatDuration(diff)
}

fun formatDuration(diffMs: Long): String {
    val sign = if (diffMs < 0) "-" else ""
    val sec = kotlin.math.abs(diffMs) / 1000
    val h = sec / 3600
    val m = (sec % 3600) / 60
    val s = sec % 60
    return "%s%02d:%02d:%02d".format(Locale.US, sign, h, m, s)
}

/** ISO-8601 `YYYY-MM-DD[THH:MM[:SS[.fff…]]][Z|±HH[:]MM]` (no zone = UTC; the fraction is
 *  milliseconds, as the Rust `parse_iso_ms`), else Unix ms digits; null otherwise. The whole
 *  string must parse, and out-of-range fields fail. */
fun parseIsoDate(raw: String): Date? {
    if (raw.isBlank()) return null
    // A fraction of any length → exactly 3 digits (".5" is 500 ms, ".123456" is 123 ms).
    val text = Regex("""(T\d{2}:\d{2}:\d{2})[.,](\d+)""").replace(raw.trim()) {
        it.groupValues[1] + "." + it.groupValues[2].take(3).padEnd(3, '0')
    }
    // Zone `Z`, `±HH:MM` (XXX), `±HHMM` (XX), `±HH` (X), or none.
    val patterns = listOf("yyyy-MM-dd'T'HH:mm:ss.SSS", "yyyy-MM-dd'T'HH:mm:ss", "yyyy-MM-dd'T'HH:mm")
        .flatMap { t -> listOf("XXX", "XX", "X", "").map { t + it } } + "yyyy-MM-dd"
    for (p in patterns) {
        val sdf = SimpleDateFormat(p, Locale.US).apply {
            timeZone = TimeZone.getTimeZone("UTC")
            isLenient = false
        }
        val pos = ParsePosition(0)
        val parsed = runCatching { sdf.parse(text, pos) }.getOrNull()
        if (parsed != null && pos.index == text.length) return parsed
    }
    return raw.toLongOrNull()?.let { Date(it) }
}
