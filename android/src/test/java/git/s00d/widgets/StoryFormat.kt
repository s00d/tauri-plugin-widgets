package git.s00d.widgets

import androidx.test.core.app.ApplicationProvider
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.util.Locale
import java.util.TimeZone

/** Date and timer text shared by the phone widget and the watch (`Format.kt`), and the device locale tag. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryFormat {
    private val zone = TimeZone.getDefault()
    private val now = java.time.Instant.parse("2026-12-06T07:30:00Z").toEpochMilli()

    @Before
    fun utc() = TimeZone.setDefault(TimeZone.getTimeZone("UTC"))

    @After
    fun restore() = TimeZone.setDefault(zone)

    private fun ms(iso: String) = java.time.Instant.parse(iso).toEpochMilli()

    /** Given ISO strings with and without a zone, with short and long fractions, and out-of-range or trailing text, when parsed, then the whole string counts (no zone = UTC), the fraction is milliseconds, and anything else is not a date. */
    @Test
    fun parseIsoDateReadsTheWholeString() {
        assertEquals(ms("2024-06-15T10:00:00Z"), parseIsoDate("2024-06-15T10:00:00")?.time)
        assertEquals(ms("2024-06-15T10:00:00Z"), parseIsoDate("2024-06-15T10:00")?.time)
        assertEquals(ms("2024-06-15T08:00:00Z"), parseIsoDate("2024-06-15T10:00:00+02:00")?.time)
        assertEquals(ms("2024-06-15T00:00:00Z"), parseIsoDate("2024-06-15")?.time)
        assertEquals(ms("2024-06-15T10:00:00.500Z"), parseIsoDate("2024-06-15T10:00:00.5Z")?.time)
        assertEquals(ms("2024-06-15T10:00:00.123Z"), parseIsoDate("2024-06-15T10:00:00.123456Z")?.time)
        assertNull(parseIsoDate("2001-13-01"))
        assertNull(parseIsoDate("2001-02-30T10:00:00Z"))
        assertNull(parseIsoDate("2024-06-15 tomorrow"))
        assertNull(parseIsoDate(""))
        assertEquals(1234L, parseIsoDate("1234")?.time)
        assertEquals("2001-13-01", formatDateValue("2001-13-01", "date", now, Locale.US))
    }

    /** Given dates either side of now, when drawn as `relative`, `offset` and `timer`, then offset reads as relative (as the desktop renderer), timer is the elapsed time either side, and the largest whole unit is localized. */
    @Test
    fun relativeOffsetAndTimerStyles() {
        assertEquals("in 2 hours", formatDateValue("2026-12-06T09:30:00Z", "offset", now, Locale.US))
        assertEquals("in 2 hours", formatDateValue("2026-12-06T09:30:00Z", "relative", now, Locale.US))
        assertEquals("3 days ago", formatDateValue("2026-12-03T07:30:00Z", "relative", now, Locale.US))
        assertEquals("in 2 Stunden", formatDateValue("2026-12-06T09:30:00Z", "relative", now, Locale.GERMANY))
        assertEquals("00:01:30", formatDateValue("2026-12-06T07:28:30Z", "timer", now, Locale.US))
        assertEquals("00:01:30", formatDateValue("2026-12-06T07:31:30Z", "timer", now, Locale.US))
    }

    /** Given a `time` and a `date` style, when drawn in German and US English, then each follows its locale (not a fixed US 12-hour clock and ISO date). */
    @Test
    fun timeAndDateFollowTheLocale() {
        assertEquals("10:00", formatDateValue("2024-06-15T10:00:00Z", "time", now, Locale.GERMANY))
        assertTrue(formatDateValue("2024-06-15T10:00:00Z", "time", now, Locale.US).endsWith("AM"))
        assertEquals("15.06.2024", formatDateValue("2024-06-15T10:00:00Z", "date", now, Locale.GERMANY))
    }

    /** Given a countdown whose target passed and a count-up, when the timer text is built, then the countdown holds at zero (not a negative duration) and the count-up is the time since. */
    @Test
    fun expiredCountdownHoldsAtZero() {
        assertEquals("00:00:00", formatTimerValue("2026-12-06T07:29:00Z", "down", now))
        assertEquals("00:01:00", formatTimerValue("2026-12-06T07:31:00Z", "down", now))
        assertEquals("00:01:00", formatTimerValue("2026-12-06T07:29:00Z", "up", now))
    }

    /** Given a device set to Brazilian Portuguese, when the locale tag is read, then it is the BCP-47 `pt-BR` the `{{t.key}}` tables and `source` requests use. */
    @Test
    @Config(qualifiers = "pt-rBR")
    fun deviceLocaleTag() {
        assertEquals("pt-BR", currentLocaleTag(ApplicationProvider.getApplicationContext()))
    }
}
