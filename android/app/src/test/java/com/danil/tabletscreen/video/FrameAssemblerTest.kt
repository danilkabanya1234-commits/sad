package com.danil.tabletscreen.video

import com.danil.tabletscreen.protocol.HEADER_SIZE
import com.danil.tabletscreen.protocol.VideoPacket
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

/** Сборка VIDEO-фрагментов в кадры: полный кадр собирается, усечённый пакет отклонён. */
class FrameAssemblerTest {
    private fun fragment(
        frameId: Long,
        index: Int,
        count: Int,
        payload: ByteArray,
        keyframe: Boolean = false,
    ): ByteArray = VideoPacket(frameId, keyframe, index, count, payload).encode()

    @Test
    fun `кадр собирается из всех фрагментов по порядку`() {
        val assembler = FrameAssembler()
        val chunks = listOf(byteArrayOf(1, 2, 3), byteArrayOf(4, 5), byteArrayOf(6))

        assertNull(assembler.onPacket(fragment(1, 0, 3, chunks[0], keyframe = true)))
        assertNull(assembler.onPacket(fragment(1, 1, 3, chunks[1])))
        val frame = assembler.onPacket(fragment(1, 2, 3, chunks[2]))

        assertNotNull(frame)
        frame!!
        assertEquals(6, frame.size)
        assertEquals(listOf<Byte>(1, 2, 3, 4, 5, 6), frame.toList())
    }

    @Test
    fun `усечённый пакет отклонён`() {
        val assembler = FrameAssembler()
        val good = fragment(1, 0, 2, byteArrayOf(9, 9, 9), keyframe = true)

        // усечение ниже минимального валидного пакета (заголовок + тело без payload)
        val minSize = HEADER_SIZE + VideoPacket.BODY_SIZE
        for (cut in 0 until minSize) {
            assertNull("усечён до $cut байт не отклонён", assembler.onPacket(good.copyOf(cut)))
        }

        // полный пакет 0 принимается, усечённые копии ему не мешают
        assertNull(assembler.onPacket(good)) // кадр ещё не собран — ждём фрагмент 1
        val frame = assembler.onPacket(fragment(1, 1, 2, byteArrayOf(7)))
        assertNotNull(frame)
    }

    @Test
    fun `дельта до keyframe пропускается`() {
        val assembler = FrameAssembler()
        // поток начинается с дельты — базы нет, кадр не выдаётся
        assertNull(assembler.onPacket(fragment(1, 0, 1, byteArrayOf(1))))
        // пришёл keyframe — собирается
        val frame = assembler.onPacket(fragment(2, 0, 1, byteArrayOf(2), keyframe = true))
        assertNotNull(frame)
    }

    @Test
    fun `потерянный дельта-кадр переключает в ожидание keyframe`() {
        val assembler = FrameAssembler()
        assertNotNull(assembler.onPacket(fragment(1, 0, 1, byteArrayOf(1), keyframe = true)))

        // кадр 3 пришёл вместо 2 — разрыв
        assertNull(assembler.onPacket(fragment(3, 0, 1, byteArrayOf(3))))
        // дельта после разрыва не выдаётся
        assertNull(assembler.onPacket(fragment(4, 0, 1, byteArrayOf(4))))
        // keyframe восстанавливает поток
        assertNotNull(assembler.onPacket(fragment(5, 0, 1, byteArrayOf(5), keyframe = true)))
    }

    @Test
    fun `фрагмент с некорректным номером отклонён`() {
        val assembler = FrameAssembler()
        assertNull(assembler.onPacket(fragment(1, 5, 3, byteArrayOf(1))))
        assertNull(assembler.onPacket(fragment(1, 0, 0, byteArrayOf(1))))
    }
}
