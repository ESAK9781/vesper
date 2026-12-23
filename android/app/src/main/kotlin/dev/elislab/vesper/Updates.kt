package dev.elislab.vesper

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.content.pm.Signature
import android.os.Build
import android.util.Log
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
private val BETWEEN_CHECKS = TimeUnit.DAYS.toMillis(1)
private val PUT_OFF_FOR = TimeUnit.DAYS.toMillis(7)

class Release(val version: String, val address: String)

/** Looks for a newer release once a day, and installs it if the reader wants it. */
class Updates(
    private val activity: Activity,
    private val saved: SharedPreferences,
    private val background: ExecutorService,
    private val offer: UpdateOffer,
) {
    private val file = File(activity.cacheDir, "updates/$FILE")
    private var busy = false

    fun look() {
        if (busy) return
        val now = System.currentTimeMillis()
        // A clock that was set back must not stop the checks.
        if (now - saved.getLong(CHECKED, 0) in 0 until BETWEEN_CHECKS) {
            showOffer()
            return
        }
        busy = true
        background.execute {
            try {
                val found = latest()
                file.delete() // from the last update
                saved.edit {
                    putLong(CHECKED, now)
                    putString(VERSION, found?.version)
                    putString(ADDRESS, found?.address)
                }
            } catch (error: IOException) {
                Log.i("Vesper", "no word about updates", error)
            }
            activity.runOnUiThread {
                busy = false
                showOffer()
            }
        }
    }

    private fun showOffer() {
        val version = saved.getString(VERSION, null)
        val address = saved.getString(ADDRESS, null)
        val putOff = saved.getString(PUT_OFF, "")!!.split(" ")
        val wait = putOff[0] == version && System.currentTimeMillis() - (putOff.getOrNull(1)?.toLongOrNull() ?: 0) < PUT_OFF_FOR
        if (version == null || address == null || wait || !isNewer(version, BuildConfig.VERSION_NAME)) {
            offer.hide()
            return
        }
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

    private fun download(address: String) {
        if (busy) return
        busy = true
        val progress = { percent: Int ->
            activity.runOnUiThread { offer.say(activity.getString(R.string.update_downloading, percent)) }
        }
        progress(0)
        background.execute {
            val failure = try {
                fetch(address, file, progress)
                verify(file)
                null
            } catch (error: IOException) {
                Log.w("Vesper", "update failed", error)
                file.delete()
                error
            }
            activity.runOnUiThread {
                busy = false
                showOffer()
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

    /** Android checks this too, but only after asking the reader. */
    private fun verify(file: File) {
        val packages = activity.packageManager
        val update = packages.getPackageArchiveInfo(file.path, signingFlag())
            ?: throw IOException("not an app")
        val own = packages.getPackageInfo(activity.packageName, signingFlag())
        if (update.packageName != own.packageName) throw IOException("another app")
        if (PackageInfoCompat.getLongVersionCode(update) <= PackageInfoCompat.getLongVersionCode(own)) {
            throw IOException("not newer")
        }
        val signers = signers(own)
        if (signers.isEmpty() || signers(update) != signers) throw IOException("signed by somebody else")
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
