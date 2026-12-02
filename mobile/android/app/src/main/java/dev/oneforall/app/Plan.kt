package dev.oneforall.app

import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Locale
import java.util.TimeZone

// ---- which items of a playlist -------------------------------------------------

private val ITEMS = Regex("""\d{1,5}(-(\d{1,5})?)?(,\d{1,5}(-(\d{1,5})?)?)*""")

/** "1-10, 15, 20-" as the engine reads it. Empty means everything, null means it is no such list. */
fun itemsIn(text: String): String? {
    val t = text.filterNot { it.isWhitespace() }
    if (t.isEmpty()) return ""
    if (t.length > 200 || !ITEMS.matches(t)) return null
    val sound = t.split(',').all { part ->
        val from = part.substringBefore('-').toInt()
        val to = part.substringAfter('-', "").toIntOrNull()
        from > 0 && (to == null || to >= from)
    }
    return t.takeIf { sound }
}

/** Links that are likely to stand for more than one video. */
fun maybeList(url: String) = listOf("list=", "/playlist", "/sets/", "/album").any { it in url }

fun hostOf(url: String) = url.substringAfter("://").takeWhile { it !in "/?#" }.substringAfterLast('@').removePrefix("www.")

// ---- when ------------------------------------------------------------------------

const val HOUR = 3600_000L

enum class Every(val label: String, val gap: Long) { Once("All at once", 0), Hour("1 hour", HOUR), Six("6 hours", 6 * HOUR), Day("Day", 24 * HOUR) }

/** The next time the clock shows this. */
fun nextAt(hour: Int, minute: Int, now: Long, zone: TimeZone = TimeZone.getDefault()): Long {
    val c = Calendar.getInstance(zone)
    c.timeInMillis = now
    c.set(Calendar.HOUR_OF_DAY, hour); c.set(Calendar.MINUTE, minute); c.set(Calendar.SECOND, 0); c.set(Calendar.MILLISECOND, 0)
    if (c.timeInMillis <= now) c.add(Calendar.DAY_OF_MONTH, 1)
    return c.timeInMillis
}

/** A day as the date picker gives it, at midnight in UTC, together with a time of day here. */
fun startOf(day: Long, hour: Int, minute: Int, zone: TimeZone = TimeZone.getDefault()): Long {
    val d = Calendar.getInstance(TimeZone.getTimeZone("UTC")).apply { timeInMillis = day }
    return Calendar.getInstance(zone).apply {
        clear()
        set(d.get(Calendar.YEAR), d.get(Calendar.MONTH), d.get(Calendar.DAY_OF_MONTH), hour, minute)
    }.timeInMillis
}

/** When the item after this one comes. A phone that was off for days does not catch up all at once. */
fun nextDrip(last: Long, gap: Long, now: Long): Long {
    val next = last + gap
    return if (gap <= 0) now else if (next > now) next else next + ((now - next) / gap + 1) * gap
}

/** "Tue 01:00", or with the date when it is further away than a week. */
fun whenText(time: Long, now: Long, zone: TimeZone = TimeZone.getDefault()): String {
    val day = { t: Long -> SimpleDateFormat("yyyyDDD", Locale.ENGLISH).apply { timeZone = zone }.format(t) }
    val pattern = when {
        day(time) == day(now) -> "HH:mm"
        time - now < 6 * 24 * HOUR -> "EEE HH:mm"
        else -> "EEE d MMM HH:mm"
    }
    return SimpleDateFormat(pattern, Locale.ENGLISH).apply { timeZone = zone }.format(time)
}
