package com.danil.tabletscreen.input

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Нормализация координат стилуса к 0..65535. */
class CoordinateNormalizerTest {
    @Test
    fun `углы SurfaceView попадают ровно в углы протокола`() {
        assertEquals(0, CoordinateNormalizer.normalizeX(0f, 1000))
        assertEquals(0, CoordinateNormalizer.normalizeY(0f, 2000))
        assertEquals(65535, CoordinateNormalizer.normalizeX(1000f, 1000))
        assertEquals(65535, CoordinateNormalizer.normalizeY(2000f, 2000))
    }

    @Test
    fun `середина это половина диапазона`() {
        assertEquals(32767, CoordinateNormalizer.normalizeX(500f, 1000))
        assertEquals(32767, CoordinateNormalizer.normalizeY(1000f, 2000))
    }

    @Test
    fun `координаты вне SurfaceView зажимаются`() {
        assertEquals(0, CoordinateNormalizer.normalizeX(-50f, 1000))
        assertEquals(65535, CoordinateNormalizer.normalizeX(1500f, 1000))
        assertEquals(65535, CoordinateNormalizer.normalizeY(9999f, 2000))
    }

    @Test
    fun `нулевой размер не делит на ноль`() {
        assertEquals(0, CoordinateNormalizer.normalizeX(100f, 0))
        assertEquals(0, CoordinateNormalizer.normalizeY(100f, 0))
    }

    @Test
    fun `весь диапазон достижим`() {
        // монотонность и границы на реальном разрешении планшета
        var last = -1
        for (px in 0..2000 step 2) {
            val normalized = CoordinateNormalizer.normalizeX(px.toFloat(), 2000)
            assertTrue("монотонность нарушена на $px", normalized >= last)
            last = normalized
        }
        assertEquals(65535, last)
    }
}
