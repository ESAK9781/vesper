package dev.elislab.vesper

import java.time.LocalDate
import java.time.LocalTime
import java.time.ZonedDateTime
import java.time.temporal.ChronoUnit
import org.json.JSONArray
import org.json.JSONObject

/** Any later than this and a reminder is left out, as after a night switched off. */
private const val LATEST_MINUTES = 90L

/** The day of Vespers ends in the small hours, as in `office_date` in src/vespers.rs. */
private const val DAY_BEGINS = 4L

class Words(val title: String, val text: String)

/** A time on some days of the week, one bit each from Monday. */
class Alarm(
    val id: String,
    val kind: String,
    private val minutes: Int,
    private val days: Int,
    val words: Words,
    /** What a tap opens. */
    val open: String,
) {
    /** Changes with the time, so that a new time starts afresh. */
    val key = "$id|$minutes|$days"

    fun next(after: ZonedDateTime): ZonedDateTime = (0L..8L).asSequence()
        .map { after.toLocalDate().plusDays(it) }
        .filter { days shr (it.dayOfWeek.value - 1) and 1 == 1 }
        .map { ZonedDateTime.of(it, LocalTime.of(minutes / 60, minutes % 60), after.zone) }
        .first { it > after }
}

/** Until when an alarm has been dealt with, and the last date it was sent for. */
class Seen(val until: Long, val sent: String?)

/** An alarm whose time has come. */
class Rung(val alarm: Alarm, val at: ZonedDateTime)

/** What the page handed over last; `HandOver` in src/reminders.rs writes it. */
class Schedule(json: String) {
    private val all = JSONObject(json)
    val alarms: List<Alarm> = all.getJSONArray("alarms").let { list ->
        (0 until list.length()).map(list::getJSONObject).map {
            val (minutes, days) = it.getInt("minutes") to it.getInt("days")
            require(minutes in 0 until 24 * 60 && days in 1..127)
            Alarm(
                it.getString("id"), it.getString("kind"), minutes, days,
                Words(it.getString("title"), it.getString("text")), it.getString("open"),
            )
        }
    }
    private val verses: JSONObject? = all.optJSONObject("verses")
    private val due: JSONArray = all.getJSONArray("due")

    /** Vesper leaves the verses out while it is still looking them up. */
    fun keepingVerses(of: Schedule?): Schedule {
        if (verses != null || of?.verses == null) return this
        return Schedule(JSONObject(all.toString()).put("verses", of.verses).toString())
    }

    override fun toString() = all.toString()

    fun next(now: ZonedDateTime): ZonedDateTime? = alarms.minOfOrNull { it.next(now) }

    /** The alarms whose time has come since [seen], and what has been seen now. */
    fun ring(seen: Map<String, Seen>, now: ZonedDateTime): Pair<List<Rung>, Map<String, Seen>> {
        val moment = now.toInstant().toEpochMilli()
        val rung = mutableListOf<Rung>()
        val after = alarms.associate { alarm ->
            // One that has just been set does not look back.
            val before = seen[alarm.key] ?: Seen(moment, null)
            // The clock may have been set back.
            val behind = (moment - minOf(before.until, moment)).coerceAtMost(LATEST_MINUTES * 60_000)
            val at = alarm.next(now.minus(behind, ChronoUnit.MILLIS))
            // Someone travelling west meets the same hour twice.
            val date = at.toLocalDate().toString()
            val comes = at <= now && date != before.sent
            if (comes) rung += Rung(alarm, at)
            alarm.key to Seen(moment, if (comes) date else before.sent)
        }
        return rung to after
    }

    /** How many passages are due. */
    fun due(at: ZonedDateTime): Int = (0 until due.length()).count { due.getLong(it) <= at.toEpochSecond() }

    /** Whether there is still a reason for a reminder. */
    fun applies(alarm: Alarm, at: ZonedDateTime): Boolean = when (alarm.kind) {
        "vespers" -> all.optString("office") != day(at).toString()
        "streak" -> all.optString("kept") != day(at).toString()
        "memorize" -> due(at) > 0
        else -> true
    }

    /** The verse of the day itself, unless Vesper was not opened for months. */
    fun words(alarm: Alarm, at: ZonedDateTime): Words {
        val verse = verses?.optJSONObject(day(at).toString()).takeIf { alarm.kind == "verse" } ?: return alarm.words
        return Words(verse.getString("title"), verse.getString("text"))
    }

    /** When a reminder sent at [at] has had its day. */
    fun over(at: ZonedDateTime): ZonedDateTime =
        ZonedDateTime.of(day(at).plusDays(1), LocalTime.MIDNIGHT.plusHours(DAY_BEGINS), at.zone)

    private fun day(at: ZonedDateTime): LocalDate = at.toLocalDateTime().minusHours(DAY_BEGINS).toLocalDate()
}
