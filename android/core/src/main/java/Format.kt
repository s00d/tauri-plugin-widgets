package git.s00d.widgets

import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

// Date and timer text shared by the phone widget and the watch (ADR 0014, core).

fun formatDateValue(raw: String, style: String): String {
    val date = parseIsoDate(raw) ?: return raw
    val now = System.currentTimeMillis()
    return when (style.lowercase(Locale.US)) {
        "time" -> SimpleDateFormat("h:mm a", Locale.US).format(date)
        "relative" -> formatRelativeSpan(date.time - now)
        "offset" -> formatDuration(date.time - now)
        "timer" -> formatDuration(date.time - now)
        else -> SimpleDateFormat("yyyy-MM-dd", Locale.getDefault()).format(date)
    }
}

fun formatRelativeSpan(diffMs: Long): String {
    val past = diffMs < 0
    val abs = kotlin.math.abs(diffMs)
    val sec = abs / 1000
    val min = sec / 60
    val hr = min / 60
    val day = hr / 24
    val mon = day / 30
    val yr = day / 365
    val (n, unit) = when {
        yr >= 1L -> yr to if (yr == 1L) "yr" else "yrs"
        mon >= 1L -> mon to if (mon == 1L) "mo" else "mos"
        day >= 1L -> day to if (day == 1L) "day" else "days"
        hr >= 1L -> hr to if (hr == 1L) "hr" else "hrs"
        min >= 1L -> min to if (min == 1L) "min" else "mins"
        else -> sec to if (sec == 1L) "sec" else "secs"
    }
    return if (past) "$n $unit ago" else "in $n $unit"
}

fun formatTimerValue(raw: String, counting: String): String {
    val date = parseIsoDate(raw) ?: return raw
    val now = System.currentTimeMillis()
    val diff = if (counting.equals("up", true)) now - date.time else date.time - now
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

fun parseIsoDate(raw: String): Date? {
    if (raw.isBlank()) return null
    val patterns = listOf(
        "yyyy-MM-dd'T'HH:mm:ss.SSSX",
        "yyyy-MM-dd'T'HH:mm:ssX",
        "yyyy-MM-dd'T'HH:mmX",
        "yyyy-MM-dd"
    )
    for (p in patterns) {
        val sdf = SimpleDateFormat(p, Locale.US).apply { timeZone = TimeZone.getTimeZone("UTC") }
        val parsed = runCatching { sdf.parse(raw) }.getOrNull()
        if (parsed != null) return parsed
    }
    return raw.toLongOrNull()?.let { Date(it) }
}

