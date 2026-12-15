package com.danil.tabletscreen.protocol

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Roundtrip-кодек всех пакетов протокола v1, включая битые входные байты. */
class ProtocolTest {
    @Test
    fun `PEN roundtrip`() {
        val packet = PenPacket(x = 65535, y = 0, pressure = 1024, tiltX = -45, tiltY = 30, flags = PenFlags.CONTACT or PenFlags.ERASER)
        val decoded = PenPacket.decode(packet.encode())
        assertEquals(packet, decoded)
    }

    @Test
    fun `PEN усечённый и чужой отклонён`() {
        val encoded = PenPacket(1, 2, 3, 0, 0, 0).encode()
        assertNull(PenPacket.decode(encoded.copyOf(encoded.size - 1)))
        assertNull(PenPacket.decode(ByteArray(PenPacket.PACKET_SIZE)))
        assertNull(PenPacket.decode(ByteArray(0)))
    }

    @Test
    fun `VIDEO roundtrip`() {
        val packet = VideoPacket(frameId = 123456L, isKeyframe = true, fragmentIndex = 2, fragmentCount = 7, payload = byteArrayOf(10, 20, 30))
        val decoded = VideoPacket.decode(packet.encode())
        assertEquals(packet.frameId, decoded!!.frameId)
        assertEquals(packet.isKeyframe, decoded.isKeyframe)
        assertEquals(packet.fragmentIndex, decoded.fragmentIndex)
        assertEquals(packet.fragmentCount, decoded.fragmentCount)
        assertArrayEquals(packet.payload, decoded.payload)
    }

    @Test
    fun `VIDEO усечённый отклонён`() {
        val encoded = VideoPacket(1, false, 0, 1, byteArrayOf(1, 2, 3)).encode()
        // усечение ниже минимального валидного пакета (заголовок + тело без payload)
        val minSize = HEADER_SIZE + VideoPacket.BODY_SIZE
        for (cut in 0 until minSize) {
            assertNull("усечён до $cut байт не отклонён", VideoPacket.decode(encoded.copyOf(cut)))
        }
        // фрагмент без payload — тоже отклонён
        assertNull(VideoPacket.decode(encoded.copyOf(minSize)))
    }

    @Test
    fun `HEARTBEAT roundtrip`() {
        val decoded = HeartbeatPacket.decode(HeartbeatPacket(42).encode())
        assertEquals(42, decoded!!.nonce)
    }

    @Test
    fun `HELLO roundtrip`() {
        val decoded = HelloPacket.decode(HelloPacket("Lenovo Tab 11").encode())
        assertEquals("Lenovo Tab 11", decoded!!.tabletName)
    }

    @Test
    fun `ANNOUNCE roundtrip`() {
        val packet = AnnouncePacket(pcName = "DESKTOP-01", screenWidth = 1920, screenHeight = 1080, videoPort = 48771)
        val decoded = AnnouncePacket.decode(packet.encode())
        assertEquals(packet, decoded)
    }

    @Test
    fun `CONNECT и BYE roundtrip`() {
        val connect = SessionPacket(PacketType.CONNECT, sessionKey = 7)
        assertEquals(connect, SessionPacket.decode(connect.encode()))
        val bye = SessionPacket(PacketType.BYE, sessionKey = 7, reason = "занято другим планшетом")
        assertEquals(bye, SessionPacket.decode(bye.encode()))
    }

    @Test
    fun `SessionPacket не принимает другие типы`() {
        assertNull(SessionPacket.decode(HeartbeatPacket(1).encode()))
    }
}
