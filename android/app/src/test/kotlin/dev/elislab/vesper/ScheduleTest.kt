package dev.elislab.vesper

import java.time.ZonedDateTime
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class ScheduleTest {
    private val everyDay = 127

    private fun alarm(kind: String, minutes: Int, days: Int = everyDay) =
        """{"id": "$kind-0", "kind": "$kind", "minutes": $minutes, "days": $days, "title": "T", "text": "x", "open": "$kind"}"""

    private fun schedule(vararg alarms: String, rest: String = """"verses": {}, "due": []""") =
        Schedule("""{"alarms": [${alarms.joinToString()}], $rest}""")

    /** A Wednesday. */
    private fun at(time: String, day: Int = 23, zone: String = "Europe/Berlin") =
        ZonedDateTime.parse("2026-12-${day}T$time:00+00:00[UTC]").withZoneSameLocal(java.time.ZoneId.of(zone))

    /** The hours at which something was sent, when looked at in turn. */
    private fun Schedule.sentAt(vararg moments: ZonedDateTime): List<ZonedDateTime> {
        var seen = emptyMap<String, Seen>()
        return moments.flatMap { now -> ring(seen, now).also { seen = it.second }.first.map { it.at } }
    }

    @Test
    fun theNextTimeIsOnAChosenDay() {
        val weekends = schedule(alarm("reading", 9 * 60, 0b110_0000))
        assertEquals(at("09:00", 26), weekends.next(at("10:00")))
        assertEquals(at("09:00", 27), weekends.next(at("09:00", 26)))
        assertEquals(at("21:00"), schedule(alarm("verse", 21 * 60), alarm("streak", 22 * 60)).next(at("10:00")))
        assertNull(schedule().next(at("10:00")))
        val wednesdays = schedule(alarm("reading", 9 * 60, 0b000_0100))
        assertEquals(at("09:00", 30), wednesdays.next(at("09:00")))
    }

    @Test
    fun eachTimeComesOnceAndNotLongAfterwards() {
        val verse = schedule(alarm("verse", 9 * 60))
        assertEquals(listOf(at("09:00")), verse.sentAt(at("08:00"), at("09:00"), at("09:00"), at("09:10"), at("22:00")))
        assertEquals(listOf(at("09:00")), verse.sentAt(at("08:00"), at("10:15")))
        assertEquals("the phone was off", emptyList<Any>(), verse.sentAt(at("08:00"), at("11:00")))
        assertEquals("just turned on", emptyList<Any>(), verse.sentAt(at("09:05"), at("09:06")))
        assertEquals(listOf(at("09:00"), at("09:00", 24)), verse.sentAt(at("08:00"), at("09:01"), at("09:01", 24)))
    }

    @Test
    fun travelAndNewClocksDoNotRepeatIt() {
        val verse = schedule(alarm("verse", 9 * 60))
        val london = at("09:00", zone = "Europe/London")
        assertEquals(listOf(at("09:00")), verse.sentAt(at("08:00"), at("09:00"), at("08:10", zone = "Europe/London"), london))
        assertEquals("set back an hour", listOf(at("09:00")), verse.sentAt(at("08:00"), at("09:30"), at("08:30"), at("09:01")))
        assertEquals("ran ahead for a while", listOf(at("09:00")), verse.sentAt(at("23:00", 28), at("08:00"), at("09:01")))
    }

    @Test
    fun anHourThatIsSkippedInSpringStillHasItsReminder() {
        val night = schedule(alarm("prayer", 2 * 60 + 30))
        val berlin = java.time.ZoneId.of("Europe/Berlin")
        val before = ZonedDateTime.of(2027, 3, 28, 1, 0, 0, 0, berlin)
        assertEquals(ZonedDateTime.of(2027, 3, 28, 3, 30, 0, 0, berlin), night.next(before))
    }

    @Test
    fun nothingIsSentWithoutAReason() {
        val due = at("12:00").toEpochSecond()
        val kinds = listOf("vespers", "streak", "memorize", "reading", "verse", "prayer")
        val all = schedule(
            *kinds.map { alarm(it, 0) }.toTypedArray(),
            rest = """"verses": {}, "due": [$due, ${due + 3600}], "office": "2026-12-23", "kept": "2026-12-23"""",
        )
        fun sent(now: ZonedDateTime) = all.alarms.filter { all.applies(it, now) }.map { it.kind }
        assertEquals(kinds.drop(3), sent(at("11:59")))
        assertEquals(kinds.drop(2), sent(at("12:00")))
        assertEquals("the same evening", kinds.drop(2), sent(at("01:00", 24)))
        assertEquals("the next day", kinds, sent(at("04:00", 24)))
        assertEquals(listOf(0, 1, 2), listOf("11:59", "12:59", "13:00").map { all.due(at(it)) })

        val open = schedule(alarm("vespers", 0), rest = """"due": [], "office": null, "kept": null""")
        assertTrue(open.applies(open.alarms[0], at("20:00")))
    }

    @Test
    fun theVerseIsThatOfTheDay() {
        val given = """"verses": {"2026-12-23": {"title": "John 3:16", "text": "For God"}}, "due": []"""
        val schedule = schedule(alarm("verse", 0), rest = given)
        val alarm = schedule.alarms[0]
        assertEquals("John 3:16", schedule.words(alarm, at("07:00")).title)
        assertEquals("John 3:16", schedule.words(alarm, at("03:59", 24)).title)
        assertEquals("long unopened", "T", schedule.words(alarm, at("07:00", 24)).title)

        val later = schedule(alarm("verse", 0), rest = """"due": []""").keepingVerses(schedule)
        assertEquals("John 3:16", later.words(alarm, at("07:00")).title)
        assertEquals("T", schedule(alarm("verse", 0)).keepingVerses(schedule).words(alarm, at("07:00")).title)
        assertEquals("John 3:16", Schedule(later.toString()).words(alarm, at("07:00")).title)
    }

    @Test
    fun remindersGoWithTheirDay() {
        assertEquals(at("04:00", 24), schedule().over(at("21:00")))
        assertEquals(at("04:00", 24), schedule().over(at("03:00", 24)))
        assertEquals(at("04:00", 25), schedule().over(at("04:00", 24)))
    }

    @Test
    fun nonsenseIsRefused() {
        for (odd in listOf(alarm("verse", 1440), alarm("verse", 0, 0), alarm("verse", 0, 128))) {
            assertThrows(IllegalArgumentException::class.java) { schedule(odd) }
        }
        assertFalse(schedule().alarms.any())
    }
}
