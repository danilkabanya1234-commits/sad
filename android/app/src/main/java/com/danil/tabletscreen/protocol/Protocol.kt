package com.danil.tabletscreen.protocol

import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Версия протокола v1. */
const val PROTOCOL_VERSION: Int = 1

/** UDP-порт, на котором ПК слушает HELLO (обнаружение). */
const val DISCOVERY_PORT: Int = 48770

/** Магия начала любого пакета протокола v1: "TSPR". */
val MAGIC: ByteArray = byteArrayOf(0x54, 0x53, 0x50, 0x52)

/** Общий заголовок: magic(4) + version(1) + type(1). */
const val HEADER_SIZE: Int = 6

/** Типы пакетов протокола v1. */
enum class PacketType(val id: Int) {
    HELLO(0x01),
    ANNOUNCE(0x02),
    CONNECT(0x03),
    BYE(0x04),
    VIDEO(0x05),
    PEN(0x06),
    HEARTBEAT(0x07);

    companion object {
        fun fromId(id: Int): PacketType? = entries.firstOrNull { it.id == id }
    }
}

/** Флаги PEN-пакета. */
object PenFlags {
    const val CONTACT: Int = 1
    const val BUTTON_STYLUS_PRIMARY: Int = 2
    const val ERASER: Int = 4
}

/**
 * PEN-пакет: позиция стилуса, давление, наклон и флаги.
 * x и y нормализованы к 0..65535 по размеру SurfaceView,
 * pressure — 0..1024, tiltX/tiltY — наклон в градусах (-90..90).
 */
data class PenPacket(
    val x: Int,
    val y: Int,
    val pressure: Int,
    val tiltX: Int,
    val tiltY: Int,
    val flags: Int,
) {
    fun encode(): ByteArray {
        val buffer = ByteBuffer.allocate(PACKET_SIZE).order(ByteOrder.LITTLE_ENDIAN)
        writeHeader(buffer, PacketType.PEN)
        buffer.putShort(x.toShort())
        buffer.putShort(y.toShort())
        buffer.putShort(pressure.toShort())
        buffer.put(tiltX.toByte())
        buffer.put(tiltY.toByte())
        buffer.put(flags.toByte())
        return buffer.array()
    }

    companion object {
        /** x(2) + y(2) + pressure(2) + tiltX(1) + tiltY(1) + flags(1). */
        const val BODY_SIZE: Int = 9
        const val PACKET_SIZE: Int = HEADER_SIZE + BODY_SIZE

        /** Парсит PEN-пакет; возвращает null, если байты не PEN-пакет v1. */
        fun decode(bytes: ByteArray): PenPacket? {
            if (bytes.size < PACKET_SIZE) return null
            val buffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
            if (!readHeader(buffer, PacketType.PEN)) return null
            val x = buffer.short.toInt() and 0xFFFF
            val y = buffer.short.toInt() and 0xFFFF
            val pressure = buffer.short.toInt() and 0xFFFF
            val tiltX = buffer.get().toInt()
            val tiltY = buffer.get().toInt()
            val flags = buffer.get().toInt()
            return PenPacket(x, y, pressure, tiltX, tiltY, flags)
        }
    }
}

/**
 * VIDEO-пакет: один фрагмент H.264-кадра.
 * Кадр делится на фрагменты ~1400 байт; каждый несёт ID кадра, флаг keyframe,
 * номер фрагмента и общее число фрагментов кадра.
 */
data class VideoPacket(
    val frameId: Long,
    val isKeyframe: Boolean,
    val fragmentIndex: Int,
    val fragmentCount: Int,
    val payload: ByteArray,
) {
    fun encode(): ByteArray {
        val buffer = ByteBuffer.allocate(HEADER_SIZE + BODY_SIZE + payload.size).order(ByteOrder.LITTLE_ENDIAN)
        writeHeader(buffer, PacketType.VIDEO)
        buffer.putLong(frameId)
        buffer.put((if (isKeyframe) 1 else 0).toByte())
        buffer.putShort(fragmentIndex.toShort())
        buffer.putShort(fragmentCount.toShort())
        buffer.put(payload)
        return buffer.array()
    }

    companion object {
        /** frameId(8) + keyframe(1) + fragmentIndex(2) + fragmentCount(2). */
        const val BODY_SIZE: Int = 13

        /** Парсит VIDEO-пакет; возвращает null, если байты усечены или не VIDEO v1. */
        fun decode(bytes: ByteArray): VideoPacket? {
            if (bytes.size < HEADER_SIZE + BODY_SIZE) return null
            val buffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
            if (!readHeader(buffer, PacketType.VIDEO)) return null
            val frameId = buffer.long
            val isKeyframe = buffer.get().toInt() == 1
            val fragmentIndex = buffer.short.toInt() and 0xFFFF
            val fragmentCount = buffer.short.toInt() and 0xFFFF
            val payload = ByteArray(bytes.size - HEADER_SIZE - BODY_SIZE)
            buffer.get(payload)
            // Фрагмент без байтов — усечение или мусор: полезной нагрузки нет.
            if (payload.isEmpty()) return null
            return VideoPacket(frameId, isKeyframe, fragmentIndex, fragmentCount, payload)
        }
    }
}

/** HEARTBEAT: только заголовок; счётчик не нужен — важна сама живость. */
data class HeartbeatPacket(val nonce: Int) {
    fun encode(): ByteArray {
        val buffer = ByteBuffer.allocate(HEADER_SIZE + 4).order(ByteOrder.LITTLE_ENDIAN)
        writeHeader(buffer, PacketType.HEARTBEAT)
        buffer.putInt(nonce)
        return buffer.array()
    }

    companion object {
        fun decode(bytes: ByteArray): HeartbeatPacket? {
            if (bytes.size < HEADER_SIZE + 4) return null
            val buffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
            if (!readHeader(buffer, PacketType.HEARTBEAT)) return null
            return HeartbeatPacket(buffer.int)
        }
    }
}

/** HELLO планшет → broadcast: магия, версия протокола, имя планшета. */
data class HelloPacket(val tabletName: String) {
    fun encode(): ByteArray = encodeStringPacket(PacketType.HELLO, tabletName)

    companion object {
        fun decode(bytes: ByteArray): HelloPacket? {
            val body = decodeStringPacket(bytes, PacketType.HELLO) ?: return null
            return HelloPacket(body)
        }
    }
}

/** ANNOUNCE ПК → планшет: имя ПК, разрешение экрана, порт видеоканала. */
data class AnnouncePacket(
    val pcName: String,
    val screenWidth: Int,
    val screenHeight: Int,
    val videoPort: Int,
) {
    fun encode(): ByteArray {
        val nameBytes = pcName.toByteArray(Charsets.UTF_8)
        val buffer = ByteBuffer.allocate(HEADER_SIZE + 2 + nameBytes.size + 8).order(ByteOrder.LITTLE_ENDIAN)
        writeHeader(buffer, PacketType.ANNOUNCE)
        buffer.putShort(nameBytes.size.toShort())
        buffer.put(nameBytes)
        buffer.putShort(screenWidth.toShort())
        buffer.putShort(screenHeight.toShort())
        buffer.putInt(videoPort)
        return buffer.array()
    }

    companion object {
        fun decode(bytes: ByteArray): AnnouncePacket? {
            if (bytes.size < HEADER_SIZE + 2) return null
            val buffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
            if (!readHeader(buffer, PacketType.ANNOUNCE)) return null
            val nameLen = buffer.short.toInt() and 0xFFFF
            if (bytes.size < HEADER_SIZE + 2 + nameLen + 8) return null
            val nameBytes = ByteArray(nameLen)
            buffer.get(nameBytes)
            val screenWidth = buffer.short.toInt() and 0xFFFF
            val screenHeight = buffer.short.toInt() and 0xFFFF
            val videoPort = buffer.int
            return AnnouncePacket(
                pcName = String(nameBytes, Charsets.UTF_8),
                screenWidth = screenWidth,
                screenHeight = screenHeight,
                videoPort = videoPort,
            )
        }
    }
}

/**
 * CONNECT / BYE: установ и разрыв сессии.
 * [reason] у BYE — человекочитаемая причина разрыва (например, «занято другим планшетом»).
 */
data class SessionPacket(val type: PacketType, val sessionKey: Long, val reason: String = "") {
    init {
        require(type == PacketType.CONNECT || type == PacketType.BYE) {
            "SessionPacket допускает только CONNECT или BYE, получен ${type.name}"
        }
    }

    fun encode(): ByteArray {
        val reasonBytes = reason.toByteArray(Charsets.UTF_8)
        val buffer = ByteBuffer.allocate(HEADER_SIZE + 8 + 2 + reasonBytes.size).order(ByteOrder.LITTLE_ENDIAN)
        writeHeader(buffer, type)
        buffer.putLong(sessionKey)
        buffer.putShort(reasonBytes.size.toShort())
        buffer.put(reasonBytes)
        return buffer.array()
    }

    companion object {
        fun decode(bytes: ByteArray): SessionPacket? {
            if (bytes.size < HEADER_SIZE + 8 + 2) return null
            val buffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
            val typeByte = buffer.get(5).toInt()
            val type = PacketType.fromId(typeByte) ?: return null
            if (type != PacketType.CONNECT && type != PacketType.BYE) return null
            buffer.position(HEADER_SIZE)
            val sessionKey = buffer.long
            val reasonLen = buffer.short.toInt() and 0xFFFF
            if (bytes.size < HEADER_SIZE + 8 + 2 + reasonLen) return null
            val reasonBytes = ByteArray(reasonLen)
            buffer.get(reasonBytes)
            return SessionPacket(type, sessionKey, String(reasonBytes, Charsets.UTF_8))
        }
    }
}

private fun writeHeader(buffer: ByteBuffer, type: PacketType) {
    buffer.put(MAGIC)
    buffer.put(PROTOCOL_VERSION.toByte())
    buffer.put(type.id.toByte())
}

private fun readHeader(buffer: ByteBuffer, expected: PacketType): Boolean {
    val magic = ByteArray(4)
    buffer.get(magic)
    if (!magic.contentEquals(MAGIC)) return false
    if (buffer.get().toInt() != PROTOCOL_VERSION) return false
    return buffer.get().toInt() == expected.id
}

private fun encodeStringPacket(type: PacketType, value: String): ByteArray {
    val valueBytes = value.toByteArray(Charsets.UTF_8)
    val buffer = ByteBuffer.allocate(HEADER_SIZE + 2 + valueBytes.size).order(ByteOrder.LITTLE_ENDIAN)
    writeHeader(buffer, type)
    buffer.putShort(valueBytes.size.toShort())
    buffer.put(valueBytes)
    return buffer.array()
}

private fun decodeStringPacket(bytes: ByteArray, expected: PacketType): String? {
    if (bytes.size < HEADER_SIZE + 2) return null
    val buffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
    if (!readHeader(buffer, expected)) return null
    val len = buffer.short.toInt() and 0xFFFF
    if (bytes.size < HEADER_SIZE + 2 + len) return null
    val valueBytes = ByteArray(len)
    buffer.get(valueBytes)
    return String(valueBytes, Charsets.UTF_8)
}
