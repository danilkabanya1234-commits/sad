package com.danil.tabletscreen.input

/**
 * Нормализация координат стилуса к 0..65535 по размеру SurfaceView.
 * Углы SurfaceView попадают ровно в углы протокола: (0,0) и (65535,65535).
 */
object CoordinateNormalizer {
    const val MAX: Int = 65535

    fun normalizeX(x: Float, viewWidth: Int): Int = normalize(x, viewWidth)
    fun normalizeY(y: Float, viewHeight: Int): Int = normalize(y, viewHeight)

    private fun normalize(value: Float, size: Int): Int {
        if (size <= 0) return 0
        val clamped = value.coerceIn(0f, size.toFloat())
        return (clamped / size * MAX).toInt().coerceIn(0, MAX)
    }
}
