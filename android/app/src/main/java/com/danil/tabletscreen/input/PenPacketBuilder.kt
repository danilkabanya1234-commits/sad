package com.danil.tabletscreen.input

import com.danil.tabletscreen.protocol.PenFlags
import com.danil.tabletscreen.protocol.PenPacket

/**
 * Сборка PEN-пакета из выборки стилуса: давление 0..1 → 0..1024,
 * координаты — уже нормализованные 0..65535.
 */
object PenPacketBuilder {
    const val PRESSURE_MAX: Int = 1024

    fun build(sample: StylusSample, normalizedX: Int, normalizedY: Int): PenPacket {
        val pressure = (sample.pressure * PRESSURE_MAX).toInt().coerceIn(0, PRESSURE_MAX)
        var flags = 0
        if (sample.contact) flags = flags or PenFlags.CONTACT
        if (sample.buttonPrimary) flags = flags or PenFlags.BUTTON_STYLUS_PRIMARY
        if (sample.eraser) flags = flags or PenFlags.ERASER
        return PenPacket(
            x = normalizedX,
            y = normalizedY,
            pressure = pressure,
            tiltX = sample.tiltX,
            tiltY = sample.tiltY,
            flags = flags,
        )
    }
}
