package dev.elislab.vesper

import android.annotation.SuppressLint
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.text.format.DateFormat
import android.util.Log
import androidx.annotation.StringRes
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.edit
import java.time.ZonedDateTime
import java.time.temporal.ChronoUnit
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** The extra that says what a tapped notification opens. */
const val OPEN = "open"

private const val FILE = "reminders"
private const val SCHEDULE = "schedule"
private const val SEEN = "seen"
private const val BUNDLE = "bundle"
private const val RING = "dev.elislab.vesper.RING"

/** The shortest window Android grants. */
private val WINDOW = TimeUnit.MINUTES.toMillis(10)

private enum class Channel(val id: String, @param:StringRes val label: Int) {
    VESPERS("vespers", R.string.reminder_vespers),
    VERSE("verse", R.string.reminder_verse),
    MEMORIZE("memorize", R.string.reminder_memorize),
    READING("reading", R.string.reminder_reading),
    STREAK("streak", R.string.reminder_streak),
    PRAYER("prayer", R.string.reminder_prayer),
}

/**
 * Sends the reminders, from what the page handed over when Vesper was last
 * used. Nothing here needs the page, nor a connection.
 */
object Reminders {
    /** Vesper is on screen, so the reader need not be called to it. */
    @Volatile
    var inFront = false

    /** Takes a new schedule from the page in place of the last one. */
    @Synchronized
    fun take(context: Context, json: String) {
        val old = saved(context)
        val new = try {
            Schedule(json).keepingVerses(old)
        } catch (error: RuntimeException) {
            Log.w("Vesper", "a schedule that makes no sense", error)
            return
        } catch (error: JSONException) {
            Log.w("Vesper", "a schedule that makes no sense", error)
            return
        }
        store(context).edit { putString(SCHEDULE, new.toString()) }
        makeChannels(context, new)
        // What was sent and no longer holds is taken back.
        val now = ZonedDateTime.now()
        val holds = new.alarms.filter { new.applies(it, now) }.map { it.id }.toSet()
        val gone = old?.alarms.orEmpty().map { it.id }.filter { it !in holds }.toSet()
        val manager = context.getSystemService(NotificationManager::class.java)
        val shown = manager.activeNotifications.mapNotNull { it.tag }.toSet()
        gone.intersect(shown).forEach { manager.cancel(it, 0) }
        if (shown.none { it in holds }) manager.cancel(BUNDLE, 0)
        catchUp(context)
    }

    /** Sends what is due by now and sets the alarm for what comes next. */
    @Synchronized
    fun catchUp(context: Context) {
        val schedule = saved(context) ?: return
        val now = ZonedDateTime.now()
        val (rung, seen) = schedule.ring(readSeen(context), now)
        store(context).edit { putString(SEEN, write(seen)) }
        for ((alarm, at) in rung.map { it.alarm to it.at }) {
            val here = inFront && alarm.kind != "verse" && alarm.kind != "prayer"
            if (!here && schedule.applies(alarm, at)) send(context, schedule, alarm, at)
        }
        setAlarm(context, schedule.next(now))
    }

    /** For the page: whether notifications arrive, and how the phone shows the time. */
    fun access(context: Context): String {
        val manager = NotificationManagerCompat.from(context)
        val blocked = Channel.entries.map { it.id }.filter {
            manager.getNotificationChannel(it)?.importance == NotificationManager.IMPORTANCE_NONE
        }
        return JSONObject()
            .put("allowed", manager.areNotificationsEnabled())
            .put("blocked", JSONArray(blocked))
            .put("clock24", DateFormat.is24HourFormat(context))
            .toString()
    }

    private fun store(context: Context) = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)

    private fun saved(context: Context): Schedule? = try {
        store(context).getString(SCHEDULE, null)?.let(::Schedule)
    } catch (error: JSONException) {
        Log.w("Vesper", "the saved schedule is damaged", error)
        null
    }

    private fun readSeen(context: Context): Map<String, Seen> {
        val all = JSONObject(store(context).getString(SEEN, null) ?: return emptyMap())
        return all.keys().asSequence().associateWith {
            val seen = all.getJSONArray(it)
            Seen(seen.getLong(0), seen.optString(1).ifEmpty { null })
        }
    }

    private fun write(seen: Map<String, Seen>): String {
        val all = JSONObject()
        seen.forEach { (key, value) -> all.put(key, JSONArray().put(value.until).put(value.sent.orEmpty())) }
        return all.toString()
    }

    /**
     * Two alarms for the same moment, of which either does. The first is on
     * time while the phone is in use, but waits while it lies asleep; the second
     * comes even then, though Android may take its time.
     */
    private fun setAlarm(context: Context, next: ZonedDateTime?) {
        val alarms = context.getSystemService(AlarmManager::class.java)
        val (prompt, patient) = listOf(1, 2).map {
            val ring = Intent(context, ReminderReceiver::class.java).setAction(RING)
            PendingIntent.getBroadcast(context, it, ring, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        }
        if (next == null) {
            alarms.cancel(prompt)
            alarms.cancel(patient)
            return
        }
        val moment = next.toInstant().toEpochMilli()
        alarms.setWindow(AlarmManager.RTC_WAKEUP, moment, WINDOW, prompt)
        alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, moment, patient)
    }

    /** One for each kind in use, so that each can be silenced by itself. */
    private fun makeChannels(context: Context, schedule: Schedule) {
        val used = schedule.alarms.map { it.kind }.toSet()
        val channels = Channel.entries.filter { it.id in used }.map {
            NotificationChannel(it.id, context.getString(it.label), NotificationManager.IMPORTANCE_DEFAULT)
        }
        context.getSystemService(NotificationManager::class.java).createNotificationChannels(channels)
    }

    @SuppressLint("MissingPermission")
    private fun send(context: Context, schedule: Schedule, alarm: Alarm, at: ZonedDateTime) {
        val manager = NotificationManagerCompat.from(context)
        val channel = Channel.entries.find { it.id == alarm.kind }
        if (channel == null || !manager.areNotificationsEnabled()) return
        val words = when (channel) {
            Channel.MEMORIZE -> schedule.due(at).let {
                Words(alarm.words.title, context.resources.getQuantityString(R.plurals.passages_due, it, it))
            }
            else -> schedule.words(alarm, at)
        }
        val open = Intent(context, MainActivity::class.java).setAction(Intent.ACTION_VIEW).putExtra(OPEN, alarm.open)
        fun notification(title: String, text: String?) = NotificationCompat.Builder(context, channel.id)
            .setSmallIcon(R.drawable.ic_reminder)
            .setColor(context.getColor(R.color.rubric))
            .setContentTitle(title)
            .setContentText(text)
            .setWhen(at.toInstant().toEpochMilli())
        fun whole() = notification(words.title, words.text.ifEmpty { null })
            .setStyle(NotificationCompat.BigTextStyle().bigText(words.text))
            .setCategory(Notification.CATEGORY_REMINDER)
            .setContentIntent(
                PendingIntent.getActivity(
                    context, alarm.id.hashCode(), open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                ),
            )
            .setAutoCancel(true)
            .setGroup(BUNDLE)
            // Yesterday's reminders do not pile up.
            .setTimeoutAfter(ChronoUnit.MILLIS.between(ZonedDateTime.now(), schedule.over(at)).coerceAtLeast(1))
            // Where a locked phone hides what is private, only a verse is shown.
            .setVisibility(if (channel == Channel.VERSE) NotificationCompat.VISIBILITY_PUBLIC else NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(notification(context.getString(channel.label), null).build().takeIf { channel != Channel.VERSE })
        manager.notify(alarm.id, 0, whole().build())
        // Android would bundle several by itself, and a tap on that leads
        // nowhere. A tap on this one opens the newest. It is not seen alone.
        val bundle = whole().setGroupSummary(true).setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
        manager.notify(BUNDLE, 0, bundle.build())
    }
}

/** Runs when a reminder is due, and whenever Android has dropped or shifted the alarms. */
class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            RING,
            Intent.ACTION_BOOT_COMPLETED,
            Intent.ACTION_MY_PACKAGE_REPLACED,
            Intent.ACTION_TIME_CHANGED,
            Intent.ACTION_TIMEZONE_CHANGED,
            -> Reminders.catchUp(context)
        }
    }
}
