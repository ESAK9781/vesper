package dev.elislab.vesper

import android.app.Activity
import android.app.AlarmManager
import android.app.PendingIntent
import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.content.pm.Signature
import android.net.ConnectivityManager
import android.os.Build
import android.os.SystemClock
import android.util.Log
import androidx.annotation.RequiresApi
import androidx.core.content.FileProvider
import androidx.core.content.edit
import androidx.core.content.pm.PackageInfoCompat
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.ExecutorService
import java.util.concurrent.TimeUnit
import org.json.JSONException
import org.json.JSONObject

private const val FILE = "Vesper.apk"
private const val DOWNLOADS = "https://github.com/ESAK9781/vesper/releases/download/"
private const val CHECKED = "update_checked"
private const val VERSION = "update_version"
private const val ADDRESS = "update_address"
private const val PUT_OFF = "update_put_off"
private const val LARGEST_ANSWER = 4 * 1024 * 1024
private const val LARGEST_UPDATE = 200 * 1024 * 1024
/** The version that lies downloaded and checked, to be installed quietly. */
private const val READY = "update_ready"
/** The version that Android would not install without asking. */
private const val NEEDS_ASKING = "update_needs_asking"
private const val INSTALL = "dev.elislab.vesper.INSTALL"
private const val INSTALLED = "dev.elislab.vesper.INSTALLED"
private val BETWEEN_CHECKS = TimeUnit.HOURS.toMillis(1)
private val PUT_OFF_FOR = TimeUnit.DAYS.toMillis(7)
/** An update ends the app, so everything has to be saved and the reader gone. */
private val AFTER_LEAVING = TimeUnit.MINUTES.toMillis(2)

class Release(val version: String, val address: String)

/**
 * Looks for a newer release every hour of use. Once the reader has allowed
 * Vesper to install apps, Android 12 and later let it update itself: the update
 * is downloaded quietly and installed after the reader has left. Otherwise, and
 * where a download costs money, the reader is asked.
 */
class Updates(
    private val activity: Activity,
    private val saved: SharedPreferences,
    private val background: ExecutorService,
    private val offer: UpdateOffer,
) {
    private val file = updateFile(activity)
    private var busy = false

    fun look() {
        if (busy) return
        val now = System.currentTimeMillis()
        // A clock that was set back must not stop the checks.
        if (now - saved.getLong(CHECKED, 0) in 0 until BETWEEN_CHECKS) showOffer() else ask { showOffer() }
    }

    /** For the button in the settings: offers a newer version even if it was put off. */
    fun lookNow(answer: (String) -> Unit) {
        fun say(state: String, version: String = "") = answer(JSONObject().put("state", state).put("version", version).toString())
        if (busy) return say("busy")
        ask { reached ->
            val version = saved.getString(VERSION, null)
            val address = saved.getString(ADDRESS, null)
            when {
                !reached -> say("unreached")
                version == null || address == null || !isNewer(version, BuildConfig.VERSION_NAME) -> say("newest")
                else -> {
                    saved.edit { remove(PUT_OFF) }
                    offerUpdate(version, address)
                    say("newer", version)
                }
            }
        }
    }

    /** Asks GitHub, and says whether it answered. */
    private fun ask(then: (Boolean) -> Unit) {
        busy = true
        background.execute {
            val reached = try {
                val found = latest()
                if (found == null || found.version != saved.getString(READY, null)) {
                    saved.edit { remove(READY) }
                    file.delete() // from the last update
                }
                saved.edit {
                    putLong(CHECKED, System.currentTimeMillis())
                    putString(VERSION, found?.version)
                    putString(ADDRESS, found?.address)
                }
                true
            } catch (error: IOException) {
                Log.i("Vesper", "no word about updates", error)
                false
            }
            activity.runOnUiThread {
                busy = false
                then(reached)
            }
        }
    }

    private fun showOffer() {
        val version = saved.getString(VERSION, null)
        val address = saved.getString(ADDRESS, null)
        val putOff = saved.getString(PUT_OFF, "")!!.split(" ")
        val wait = putOff[0] == version && System.currentTimeMillis() - (putOff.getOrNull(1)?.toLongOrNull() ?: 0) < PUT_OFF_FOR
        val newer = version != null && address != null && isNewer(version, BuildConfig.VERSION_NAME)
        if (newer && saved.getString(READY, null) == version && file.exists()) {
            offer.hide()
            return
        }
        if (newer && mayInstallQuietly(version)) {
            offer.hide()
            downloadQuietly(version, address)
            return
        }
        if (!newer || wait) {
            offer.hide()
            return
        }
        offerUpdate(version, address)
    }

    private fun offerUpdate(version: String, address: String) {
        offer.show(
            activity.getString(R.string.update_available, version),
            onUpdate = { download(address) },
            onLater = {
                saved.edit { putString(PUT_OFF, "$version ${System.currentTimeMillis()}") }
                offer.hide()
            },
        )
    }

    private fun latest(): Release? {
        val connection = open(URL(BuildConfig.RELEASES))
        try {
            if (connection.responseCode != HttpURLConnection.HTTP_OK) throw IOException("status ${connection.responseCode}")
            val answer = connection.inputStream.use { readAll(it, LARGEST_ANSWER, System.nanoTime() + TimeUnit.MINUTES.toNanos(1)) }
            return parseRelease(answer.decodeToString(), if (BuildConfig.DEBUG) "" else DOWNLOADS)
        } finally {
            connection.disconnect()
        }
    }

    /** Whether Android would install this without a question, and the download is free. */
    private fun mayInstallQuietly(version: String) = Build.VERSION.SDK_INT >= 31 &&
        activity.packageManager.canRequestPackageInstalls() &&
        saved.getString(NEEDS_ASKING, null) != version &&
        !activity.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered

    private fun downloadQuietly(version: String, address: String) {
        if (busy) return
        busy = true
        background.execute {
            try {
                fetch(address, file) {}
                verify(activity, file)
                saved.edit { putString(READY, version) }
            } catch (error: IOException) {
                Log.w("Vesper", "no quiet update", error)
                file.delete()
            }
            activity.runOnUiThread {
                busy = false
                // The reader may have left while it was downloading.
                if (!onScreen) left()
            }
        }
    }

    private var onScreen = false

    fun returned() {
        onScreen = true
        activity.getSystemService(AlarmManager::class.java).cancel(installLater())
    }

    fun left() {
        onScreen = false
        if (saved.getString(READY, null) == null) return
        val moment = SystemClock.elapsedRealtime() + AFTER_LEAVING
        activity.getSystemService(AlarmManager::class.java).set(AlarmManager.ELAPSED_REALTIME, moment, installLater())
    }

    private fun installLater() = PendingIntent.getBroadcast(
        activity, 0, Intent(activity, UpdateReceiver::class.java).setAction(INSTALL),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    private fun download(address: String) {
        if (busy) return
        busy = true
        val version = saved.getString(VERSION, null)
        val progress = { percent: Int ->
            activity.runOnUiThread { offer.say(activity.getString(R.string.update_downloading, percent)) }
        }
        progress(0)
        background.execute {
            val failure = try {
                // It may have been downloaded quietly already.
                if (saved.getString(READY, null) == null || !file.exists()) fetch(address, file, progress)
                verify(activity, file)
                null
            } catch (error: IOException) {
                Log.w("Vesper", "update failed", error)
                file.delete()
                error
            }
            activity.runOnUiThread {
                busy = false
                if (version != null) offerUpdate(version, address)
                if (failure == null) install(file) else offer.retitle(activity.getString(R.string.update_failed))
            }
        }
    }

    private fun fetch(address: String, file: File, progress: (Int) -> Unit) {
        val connection = open(URL(address))
        try {
            if (connection.responseCode != HttpURLConnection.HTTP_OK) throw IOException("status ${connection.responseCode}")
            val total = connection.contentLength
            var shown = 0
            file.parentFile!!.mkdirs()
            connection.inputStream.use { from ->
                file.outputStream().use { to ->
                    val buffer = ByteArray(64 * 1024)
                    var done = 0
                    while (true) {
                        val count = from.read(buffer)
                        if (count < 0) break
                        to.write(buffer, 0, count)
                        done += count
                        if (done > LARGEST_UPDATE) throw IOException("too large")
                        val percent = if (total > 0) (100L * done / total).toInt() else 0
                        if (percent != shown) progress(percent)
                        shown = percent
                    }
                }
            }
        } finally {
            connection.disconnect()
        }
    }

    private fun install(file: File) {
        val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.updates", file)
        val intent = Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, "application/vnd.android.package-archive")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        try {
            activity.startActivity(intent)
        } catch (error: ActivityNotFoundException) {
            Log.w("Vesper", "no installer", error)
            offer.retitle(activity.getString(R.string.update_failed))
        }
    }
}

/** Installs an update that is ready, unless the reader has come back. */
class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (Build.VERSION.SDK_INT < 31) return
        val saved = context.getSharedPreferences("vesper", Context.MODE_PRIVATE)
        val version = saved.getString(READY, null) ?: return
        when (intent.action) {
            INSTALL -> {
                if (Reminders.inFront) return
                val pending = goAsync()
                Thread {
                    try {
                        val file = updateFile(context)
                        verify(context, file)
                        installQuietly(context, file)
                    } catch (error: Exception) {
                        Log.w("Vesper", "no quiet update", error)
                        saved.edit { remove(READY).putString(NEEDS_ASKING, version) }
                    } finally {
                        pending.finish()
                    }
                }.start()
            }
            // Only ever heard when it failed: a new version replaces this one.
            INSTALLED -> {
                val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
                if (status == PackageInstaller.STATUS_SUCCESS) return
                Log.w("Vesper", "no quiet update: $status ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
                saved.edit { remove(READY).putString(NEEDS_ASKING, version) }
                val session = intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, 0)
                try {
                    context.packageManager.packageInstaller.abandonSession(session)
                } catch (_: SecurityException) {
                    // It is gone already.
                }
            }
        }
    }
}

@RequiresApi(31)
private fun installQuietly(context: Context, file: File) {
    val installer = context.packageManager.packageInstaller
    val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
        setAppPackageName(context.packageName)
        setSize(file.length())
        setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
    }
    installer.openSession(installer.createSession(params)).use { session ->
        session.openWrite(FILE, 0, file.length()).use { to ->
            file.inputStream().use { it.copyTo(to) }
            session.fsync(to)
        }
        // Android adds what came of it to the intent.
        val done = PendingIntent.getBroadcast(
            context, 1, Intent(context, UpdateReceiver::class.java).setAction(INSTALLED),
            PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        session.commit(done.intentSender)
    }
}

private fun updateFile(context: Context) = File(context.cacheDir, "updates/$FILE")

/** Android checks this too, but only after asking the reader. */
private fun verify(context: Context, file: File) {
    val packages = context.packageManager
    val update = packages.getPackageArchiveInfo(file.path, signingFlag())
        ?: throw IOException("not an app")
    val own = packages.getPackageInfo(context.packageName, signingFlag())
    if (update.packageName != own.packageName) throw IOException("another app")
    if (PackageInfoCompat.getLongVersionCode(update) <= PackageInfoCompat.getLongVersionCode(own)) {
        throw IOException("not newer")
    }
    val signers = signers(own)
    if (signers.isEmpty() || signers(update) != signers) throw IOException("signed by somebody else")
}

@Suppress("DEPRECATION")
private fun signingFlag(): Int =
    if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES else PackageManager.GET_SIGNATURES

@Suppress("DEPRECATION")
private fun signers(info: PackageInfo): Set<Signature> =
    (if (Build.VERSION.SDK_INT >= 28) info.signingInfo?.apkContentsSigners else info.signatures).orEmpty().toSet()

/** The release in GitHub's answer, if it has the app and comes from [source]. */
fun parseRelease(json: String, source: String): Release? = try {
    val release = JSONObject(json)
    val files = release.getJSONArray("assets")
    (0 until files.length()).map(files::getJSONObject)
        .firstOrNull { it.getString("name") == FILE }
        ?.getString("browser_download_url")
        ?.takeIf { it.startsWith(source) }
        ?.let { Release(release.getString("tag_name").removePrefix("v"), it) }
} catch (error: JSONException) {
    throw IOException(error)
}

/** Compares versions like 1.2.10 number by number. */
fun isNewer(version: String, than: String): Boolean {
    fun numbers(text: String) = text.split(".").map { it.toIntOrNull() }
        .takeIf { null !in it }?.filterNotNull()
    val a = numbers(version) ?: return false
    val b = numbers(than) ?: return false
    val first = (0 until maxOf(a.size, b.size)).firstOrNull { a.getOrElse(it) { 0 } != b.getOrElse(it) { 0 } }
    return first != null && a.getOrElse(first) { 0 } > b.getOrElse(first) { 0 }
}
