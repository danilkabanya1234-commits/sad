package com.danil.tabletscreen.video

import android.media.MediaCodec
import android.media.MediaFormat
import android.view.Surface

/**
 * Аппаратный декодер H.264 поверх Surface: MediaCodec в low-latency режиме,
 * кадр отдаётся напрямую в Surface без промежуточных буферов.
 */
class H264SurfaceDecoder(private val surface: Surface) {
    private var codec: MediaCodec? = null

    /** Создаёт и конфигурирует декодер; возвращает true при успехе. */
    fun setup(width: Int, height: Int): Boolean {
        return try {
            val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
                // Минимальная буферизация: low-latency ключ, где поддерживается
                setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
                setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, MAX_INPUT_SIZE)
            }
            val newCodec = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
            newCodec.configure(format, surface, null, 0)
            newCodec.start()
            codec = newCodec
            true
        } catch (e: Exception) {
            codec = null
            false
        }
    }

    /** Отдаёт кадр в декодер. */
    fun submitFrame(frame: ByteArray) {
        val current = codec ?: return
        val bufferInfo = MediaCodec.BufferInfo()
        val inputIndex = current.dequeueInputBuffer(TIMEOUT_US)
        if (inputIndex < 0) return // декодер занят — кадр пропущен, буферизация минимальна
        val inputBuffer = current.getInputBuffer(inputIndex) ?: return
        inputBuffer.clear()
        inputBuffer.put(frame)
        current.queueInputBuffer(inputIndex, 0, frame.size, System.nanoTime() / 1000, 0)
    }

    /** Вытягивает готовые выходные буферы (рендер в Surface). */
    fun drainOutput() {
        val current = codec ?: return
        val bufferInfo = MediaCodec.BufferInfo()
        while (true) {
            val outIndex = current.dequeueOutputBuffer(bufferInfo, TIMEOUT_US)
            if (outIndex < 0) break
            current.releaseOutputBuffer(outIndex, true) // рендерим сразу в Surface
            if (bufferInfo.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) break
        }
    }

    fun release() {
        codec?.let { c ->
            runCatching {
                c.stop()
                c.release()
            }
        }
        codec = null
    }

    companion object {
        private const val TIMEOUT_US: Long = 2000
        private const val MAX_INPUT_SIZE: Int = 2 * 1024 * 1024
    }
}
