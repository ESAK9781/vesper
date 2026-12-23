package dev.elislab.vesper

import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
import java.util.zip.GZIPInputStream
import java.util.zip.GZIPOutputStream

/** Well above the largest whole translation. */
private const val LARGEST = 64 * 1024 * 1024
private const val MOST_REDIRECTS = 5
private val LONGEST_DOWNLOAD = TimeUnit.MINUTES.toNanos(3)
private val PAGES_STAY_FRESH = TimeUnit.DAYS.toMillis(30)

class Document(val status: Int, val body: ByteArray)

/**
 * Bible texts and commentaries: from the network the first time, and from
 * files in [folder] after that. All calls block.
 *
 * [mayAsk] decides about every host, those of redirects included.
 */
class Texts(private val folder: File, private val mayAsk: (String) -> Boolean) {

    /** Throws [IOException] if the document is neither saved nor within reach. */
    fun get(address: String): Document {
        val url = URL(address)
        check(url)
        val file = File(folder, fileName(address))
        val saved = file.isFile
        if (saved && staysValid(url, System.currentTimeMillis() - file.lastModified())) {
            return Document(HttpURLConnection.HTTP_OK, read(file))
        }
        return try {
            download(url).also { if (it.status == HttpURLConnection.HTTP_OK) save(file, it.body) }
        } catch (error: IOException) {
            if (!saved) throw error
            Document(HttpURLConnection.HTTP_OK, read(file))
        }
    }

    fun forget() {
        folder.deleteRecursively()
    }

    private fun check(url: URL) {
        if (url.protocol != "https" || url.port !in setOf(-1, 443) || url.userInfo != null || !mayAsk(url.host.lowercase())) {
            throw IOException("not allowed")
        }
    }

    private fun download(start: URL): Document {
        val deadline = System.nanoTime() + LONGEST_DOWNLOAD
        var url = start
        repeat(MOST_REDIRECTS) {
            val connection = open(url)
            // Each step is checked, so a redirect leads nowhere new.
            connection.instanceFollowRedirects = false
            try {
                val status = connection.responseCode
                val next = connection.getHeaderField("Location")
                if (status in 300..399 && next != null) {
                    url = URL(url, next)
                    check(url)
                    return@repeat
                }
                val stream = if (status < 400) connection.inputStream else connection.errorStream
                return Document(status, stream?.use { readAll(it, LARGEST, deadline) } ?: ByteArray(0))
            } finally {
                connection.disconnect()
            }
        }
        throw IOException("too many redirects")
    }

    private fun read(file: File): ByteArray =
        GZIPInputStream(file.inputStream()).use { it.readBytes() }

    /** A full disk must not keep anybody from reading. */
    private fun save(file: File, body: ByteArray) {
        var part: File? = null
        try {
            part = File.createTempFile(file.name, ".part", folder.apply { mkdirs() })
            GZIPOutputStream(part.outputStream()).use { it.write(body) }
            if (!part.renameTo(file)) part.delete()
        } catch (_: IOException) {
            part?.delete()
        }
    }

    companion object {
        /** Bible texts do not change. The lists of them grow, and web pages get corrected. */
        fun staysValid(url: URL, age: Long): Boolean = when {
            url.host != "bible.helloao.org" -> age < PAGES_STAY_FRESH
            else -> "/available_" !in url.path
        }

        fun fileName(address: String): String =
            MessageDigest.getInstance("SHA-256").digest(address.toByteArray())
                .joinToString("") { "%02x".format(it) } + ".gz"
    }
}

fun open(url: URL): HttpURLConnection = (url.openConnection() as HttpURLConnection).apply {
    connectTimeout = 10_000
    readTimeout = 20_000
    useCaches = false
    setRequestProperty("User-Agent", "Vesper/${BuildConfig.VERSION_NAME}")
}

/** Reads to the end, but not more than [limit] bytes nor past [deadline] (of `nanoTime`). */
fun readAll(stream: InputStream, limit: Int, deadline: Long, progress: (Int) -> Unit = {}): ByteArray {
    val out = java.io.ByteArrayOutputStream()
    val buffer = ByteArray(64 * 1024)
    while (true) {
        val count = stream.read(buffer)
        if (count < 0) return out.toByteArray()
        out.write(buffer, 0, count)
        if (out.size() > limit) throw IOException("too large")
        if (System.nanoTime() > deadline) throw IOException("too slow")
        progress(out.size())
    }
}
