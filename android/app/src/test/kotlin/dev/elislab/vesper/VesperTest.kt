package dev.elislab.vesper

import java.io.File
import java.io.IOException
import java.net.URL
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class VesperTest {
    @Test
    fun versionsCompareByNumber() {
        assertTrue(isNewer("0.10.0", "0.9.9"))
        assertTrue(isNewer("1.0.0", "0.9.9"))
        assertFalse(isNewer("0.2.0", "0.2.0"))
        assertFalse(isNewer("0.1.9", "0.2.0"))
        assertFalse(isNewer("nightly", "0.2.0"))
    }

    @Test
    fun onlyTheAppFromVespersOwnReleasesIsOffered() {
        fun release(name: String, address: String) =
            """{"tag_name": "v1.2.3", "assets": [{"name": "$name", "browser_download_url": "$address"}]}"""
        val own = "https://github.com/ESAK9781/vesper/releases/download/"
        assertEquals("1.2.3", parseRelease(release("Vesper.apk", "${own}v1.2.3/Vesper.apk"), own)?.version)
        assertNull(parseRelease(release("Vesper.dmg", "${own}v1.2.3/Vesper.dmg"), own))
        assertNull(parseRelease(release("Vesper.apk", "https://example.org/Vesper.apk"), own))
        assertThrows(IOException::class.java) { parseRelease("<html>", own) }
    }

    @Test
    fun onlyAllowedHostsOverHttpsAreAsked() {
        val asked = mutableListOf<String>()
        val texts = Texts(File("unused")) { asked += it; false }
        for (address in listOf("http://bible.helloao.org/", "https://bible.helloao.org:8443/", "https://me@bible.helloao.org/", "file:///etc/hosts")) {
            assertThrows(IOException::class.java) { texts.get(address) }
        }
        assertTrue(asked.isEmpty())
        assertThrows(IOException::class.java) { texts.get("https://Example.org/") }
        assertEquals(listOf("example.org"), asked)
    }

    @Test
    fun textsStayAndListsAreRefreshed() {
        val year = 365L * 24 * 60 * 60 * 1000
        assertTrue(Texts.staysValid(URL("https://bible.helloao.org/api/BSB/GEN/1.json"), year))
        assertFalse(Texts.staysValid(URL("https://bible.helloao.org/api/available_translations.json"), 0))
        assertFalse(Texts.staysValid(URL("https://enduringword.com/bible-commentary/john-3/"), year))
    }
}
