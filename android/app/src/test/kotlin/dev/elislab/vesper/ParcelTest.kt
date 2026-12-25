package dev.elislab.vesper

import java.nio.ByteBuffer
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class ParcelTest {
    private fun pack(head: String, vararg files: ByteArray): ByteArray {
        val said = head.toByteArray()
        val buffer = ByteBuffer.allocate(4 + said.size + files.sumOf { it.size })
        buffer.putInt(said.size).put(said)
        files.forEach { buffer.put(it) }
        return buffer.array()
    }

    @Test
    fun `files come out as the page packed them`() {
        val first = byteArrayOf(1, 2, 3)
        val second = byteArrayOf(-1, 0)
        val parcel = Parcel.open(
            pack(
                """{"id":7,"what":"share","files":[{"name":"תהילים 23 (1 of 2).png","type":"image/png","size":3},{"name":"b.png","type":"image/png","size":2}]}""",
                first,
                second,
            ),
        )
        assertEquals(7, parcel.id)
        assertEquals("share", parcel.what)
        assertEquals(listOf("תהילים 23 (1 of 2).png", "b.png"), parcel.files.map { it.name })
        assertArrayEquals(first, parcel.files[0].bytes)
        assertArrayEquals(second, parcel.files[1].bytes)
    }

    @Test
    fun `a name leads to no other folder`() {
        val parcel = Parcel.open(pack("""{"id":1,"what":"save","files":[{"name":"../../x\\y.pdf","type":"application/pdf","size":0}]}"""))
        assertEquals(false, parcel.files[0].name.contains('/') || parcel.files[0].name.contains('\\'))
        assertEquals(false, parcel.files[0].name.startsWith("."))
    }
}
