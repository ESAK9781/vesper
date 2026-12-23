package dev.elislab.vesper

import android.app.Activity
import android.app.AlertDialog
import android.content.SharedPreferences
import androidx.core.content.edit
import java.util.concurrent.CompletableFuture

private const val KEY = "hosts"
private val OWN_HOSTS = setOf("bible.helloao.org", "enduringword.com", "www.enduringword.com")

/**
 * The sites Vesper may connect to: the ones it uses itself, and those of
 * commentaries the reader added, once the reader has said yes to each.
 */
class Hosts(private val activity: Activity, private val saved: SharedPreferences) {
    private val asked = HashMap<String, CompletableFuture<Boolean>>()

    /** Blocks while the reader decides, so never call it on the main thread. */
    fun allows(host: String): Boolean {
        if (host in OWN_HOSTS || host in saved.getStringSet(KEY, emptySet())!!) return true
        val answer = synchronized(asked) {
            asked.getOrPut(host) { CompletableFuture<Boolean>().also { activity.runOnUiThread { ask(host, it) } } }
        }
        return answer.get()
    }

    private fun ask(host: String, answer: CompletableFuture<Boolean>) {
        if (activity.isFinishing || activity.isDestroyed) {
            answer.complete(false)
            return
        }
        AlertDialog.Builder(activity)
            .setTitle(activity.getString(R.string.host_question, host))
            .setMessage(R.string.host_explanation)
            .setPositiveButton(R.string.allow) { _, _ ->
                saved.edit { putStringSet(KEY, saved.getStringSet(KEY, emptySet())!! + host) }
                answer.complete(true)
            }
            .setNegativeButton(R.string.refuse) { _, _ -> answer.complete(false) }
            .setOnDismissListener { answer.complete(false) }
            .show()
    }
}
