package dev.elislab.vesper

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ContentValues
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.RequiresApi
import androidx.core.content.FileProvider
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.nio.ByteBuffer
import java.util.concurrent.ExecutorService
import org.json.JSONObject

/** Android tells providers apart by their class, and updates have the other. */
class SharedFiles : FileProvider()

/** A picture or a PDF that Vesper made. */
class Made(val name: String, val type: String, val bytes: ByteArray)

/** What the page wants done with files, as `assets/bridge.js` packs it. */
class Parcel(val id: Int, val what: String, val files: List<Made>) {
    companion object {
        fun open(message: ByteArray): Parcel {
            val buffer = ByteBuffer.wrap(message)
            val head = JSONObject(ByteArray(buffer.getInt()).also { buffer.get(it) }.decodeToString())
            val list = head.getJSONArray("files")
            val files = List(list.length()) { i ->
                val file = list.getJSONObject(i)
                // The page is Vesper's own, but a name must never lead to another folder.
                val name = file.getString("name").replace(Regex("""[/\\\x00]"""), " ").trim().trimStart('.').ifEmpty { "Vesper" }
                Made(name, file.getString("type"), ByteArray(file.getInt("size")).also { buffer.get(it) })
            }
            return Parcel(head.getInt("id"), head.getString("what"), files)
        }
    }
}

/**
 * Passes pictures and PDFs on to other apps, or keeps them where the reader finds
 * them. Neither needs a permission.
 */
class Outgoing(private val activity: ComponentActivity, private val background: ExecutorService) {
    /** Before Android 10 the reader says where each file goes. */
    private var chosen: ((Uri?) -> Unit)? = null
    private val choose = activity.registerForActivityResult(ActivityResultContracts.CreateDocument("*/*")) { place ->
        chosen.also { chosen = null }?.invoke(place)
    }

    fun take(message: ByteArray, answer: (Int, Document) -> Unit) {
        background.execute {
            val parcel = try {
                Parcel.open(message)
            } catch (error: Exception) {
                Log.w("Vesper", "files that could not be read", error)
                return@execute
            }
            val done = { state: String, place: String ->
                val told = JSONObject().put("state", state).put("place", place).toString()
                activity.runOnUiThread { answer(parcel.id, Document(HttpURLConnection.HTTP_OK, told.toByteArray())) }
            }
            try {
                when {
                    parcel.what == "share" -> share(parcel.files, done)
                    Build.VERSION.SDK_INT >= 29 -> keep(parcel.files, done)
                    else -> activity.runOnUiThread { ask(parcel.files, done) }
                }
            } catch (error: Exception) {
                Log.w("Vesper", "could not ${parcel.what} files", error)
                done("failed", "")
            }
        }
    }

    private fun share(files: List<Made>, done: (String, String) -> Unit) {
        val folder = File(activity.cacheDir, "shared")
        // The last ones have been read by now.
        folder.deleteRecursively()
        if (!folder.mkdirs()) throw IOException("no folder for shared files")
        val places = files.map { made ->
            val file = File(folder, made.name).apply { writeBytes(made.bytes) }
            FileProvider.getUriForFile(activity, "${activity.packageName}.shared", file)
        }
        val send = Intent(if (places.size == 1) Intent.ACTION_SEND else Intent.ACTION_SEND_MULTIPLE).apply {
            type = files.first().type
            if (places.size == 1) putExtra(Intent.EXTRA_STREAM, places.first())
            else putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(places))
            // Also shows the picture in the dialog.
            clipData = ClipData.newUri(activity.contentResolver, files.first().name, places.first()).apply {
                places.drop(1).forEach { addItem(ClipData.Item(it)) }
            }
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        activity.runOnUiThread {
            try {
                activity.startActivity(Intent.createChooser(send, null))
                done("shared", "")
            } catch (error: ActivityNotFoundException) {
                Log.w("Vesper", "nothing to share with", error)
                done("failed", "")
            }
        }
    }

    /** Pictures go to the gallery, and everything else to the downloads. */
    @RequiresApi(29)
    private fun keep(files: List<Made>, done: (String, String) -> Unit) {
        val resolver = activity.contentResolver
        val pictures = files.all { it.type.startsWith("image/") }
        for (made in files) {
            val folder = if (pictures) Environment.DIRECTORY_PICTURES else Environment.DIRECTORY_DOWNLOADS
            val values = ContentValues().apply {
                put(MediaStore.MediaColumns.DISPLAY_NAME, made.name)
                put(MediaStore.MediaColumns.MIME_TYPE, made.type)
                put(MediaStore.MediaColumns.RELATIVE_PATH, "$folder/Vesper")
                put(MediaStore.MediaColumns.IS_PENDING, 1)
            }
            val shelf = if (pictures) MediaStore.Images.Media.EXTERNAL_CONTENT_URI else MediaStore.Downloads.EXTERNAL_CONTENT_URI
            val place = resolver.insert(shelf, values) ?: throw IOException("no place for ${made.name}")
            try {
                write(place, made)
                resolver.update(place, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
            } catch (error: IOException) {
                resolver.delete(place, null, null)
                throw error
            }
        }
        done("saved", if (pictures) "your pictures" else "your downloads")
    }

    private fun write(place: Uri, made: Made) {
        val stream = activity.contentResolver.openOutputStream(place) ?: throw IOException("cannot write ${made.name}")
        stream.use { it.write(made.bytes) }
    }

    private fun ask(files: List<Made>, done: (String, String) -> Unit) {
        val made = files.firstOrNull() ?: return done("saved", "")
        chosen = { place ->
            if (place == null) done("left", "") else background.execute {
                try {
                    write(place, made)
                    activity.runOnUiThread { ask(files.drop(1), done) }
                } catch (error: IOException) {
                    Log.w("Vesper", "could not keep ${made.name}", error)
                    done("failed", "")
                }
            }
        }
        try {
            choose.launch(made.name)
        } catch (error: ActivityNotFoundException) {
            Log.w("Vesper", "nothing to choose a place with", error)
            chosen = null
            done("failed", "")
        }
    }
}
