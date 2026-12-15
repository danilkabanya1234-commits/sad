package com.danil.tabletscreen.video

import com.danil.tabletscreen.protocol.VideoPacket

/**
 * Собирает VIDEO-фрагменты в кадры H.264.
 *
 * Правила из спеки:
 * - усечённые пакеты (не распарсились) отклоняются;
 * - кадр выдаётся только когда собраны все его фрагменты;
 * - пропущенный дельта-кадр не имеет базы: сборщик переключается в режим
 *   «ждём keyframe» и выдаёт только keyframes, пока база не восстановлена.
 */
class FrameAssembler {
    private var nextFrameId: Long = -1
    private var waitingForKeyframe: Boolean = true
    private var pending: MutableMap<Int, ByteArray>? = null
    private var pendingFrameId: Long = -1
    private var pendingCount: Int = 0

    /** Обрабатывает сырой UDP-пакет; возвращает собранный кадр или null. */
    fun onPacket(bytes: ByteArray): ByteArray? {
        val packet = VideoPacket.decode(bytes) ?: return null // усечённый/чужой пакет — отклонён
        return onFragment(packet)
    }

    /** Обрабатывает уже распарсенный фрагмент. */
    fun onFragment(packet: VideoPacket): ByteArray? {
        if (packet.fragmentCount <= 0 || packet.fragmentIndex >= packet.fragmentCount) return null

        // Продолжение текущего кадра собирается всегда — гейт keyframe
        // применяется только к началу нового кадра.
        val isContinuation = pending != null && packet.frameId == pendingFrameId
        if (!isContinuation) {
            val hasBase = !waitingForKeyframe && packet.frameId == nextFrameId
            if (!packet.isKeyframe && !hasBase) {
                waitingForKeyframe = true
                pending = null
                return null
            }
            pending = HashMap()
            pendingFrameId = packet.frameId
            pendingCount = packet.fragmentCount
        }

        val fragments = pending!!
        fragments[packet.fragmentIndex] = packet.payload
        if (fragments.size < pendingCount) return null

        val frame = assemble(fragments, pendingCount)
        nextFrameId = packet.frameId + 1
        waitingForKeyframe = false
        pending = null
        return frame
    }

    /** Все индексы 0..count-1 различны и в диапазоне, size == count — кадр полный. */
    private fun assemble(fragments: Map<Int, ByteArray>, count: Int): ByteArray {
        var totalSize = 0
        for (i in 0 until count) totalSize += fragments.getValue(i).size
        val frame = ByteArray(totalSize)
        var offset = 0
        for (i in 0 until count) {
            val chunk = fragments.getValue(i)
            chunk.copyInto(frame, offset)
            offset += chunk.size
        }
        return frame
    }

    /** Сброс состояния (например, при переподключении). */
    fun reset() {
        nextFrameId = -1
        waitingForKeyframe = true
        pending = null
        pendingFrameId = -1
        pendingCount = 0
    }
}
