package com.danil.tabletscreen.input

import android.view.MotionEvent
import androidx.test.core.view.MotionEventBuilder
import com.danil.tabletscreen.protocol.PenFlags
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Palm rejection: не-стилус отброшен всегда; стилус превращается в PEN-пакет. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StylusFilterTest {
    private val viewWidth = 1000
    private val viewHeight = 2000

    /** Событие от одного указателя с заданным toolType. */
    private fun event(
        toolType: Int,
        action: Int = MotionEvent.ACTION_DOWN,
        x: Float = 250f,
        y: Float = 500f,
        pressure: Float = 0.5f,
        orientation: Float = 0.2617994f, // 15 градусов
        buttonState: Int = 0,
    ): MotionEvent {
        val properties = MotionEvent.PointerProperties().apply {
            this.id = 0
            this.toolType = toolType
        }
        val coords = MotionEvent.PointerCoords().apply {
            this.x = x
            this.y = y
            this.pressure = pressure
            this.orientation = orientation
        }
        return MotionEventBuilder.newBuilder()
            .setAction(action)
            .setPointer(properties, coords)
            .setButtonState(buttonState)
            .build()
    }

    @Test
    fun `палец отброшен`() {
        val finger = event(MotionEvent.TOOL_TYPE_FINGER)
        assertNull(StylusFilter.filter(finger, viewWidth, viewHeight))
    }

    @Test
    fun `мышь отброшена`() {
        val mouse = event(MotionEvent.TOOL_TYPE_MOUSE)
        assertNull(StylusFilter.filter(mouse, viewWidth, viewHeight))
    }

    @Test
    fun `стилус превращён в PEN-пакет с корректными полями`() {
        val stylus = event(
            toolType = MotionEvent.TOOL_TYPE_STYLUS,
            buttonState = MotionEvent.BUTTON_STYLUS_PRIMARY,
        )
        val sample = StylusFilter.filter(stylus, viewWidth, viewHeight)
        assertNotNull(sample)
        sample!!
        assertEquals(250f, sample.x, 0.001f)
        assertEquals(500f, sample.y, 0.001f)
        assertEquals(0.5f, sample.pressure, 0.001f)
        assertEquals(15, sample.tiltX)
        assertEquals(true, sample.contact)
        assertEquals(true, sample.buttonPrimary)

        val packet = PenPacketBuilder.build(sample, 16383, 16383)
        assertEquals(16383, packet.x)
        assertEquals(16383, packet.y)
        assertEquals(512, packet.pressure) // 0.5 * 1024
        assertEquals(PenFlags.CONTACT or PenFlags.BUTTON_STYLUS_PRIMARY, packet.flags)
    }

    @Test
    fun `стилус без контакта не помечает CONTACT`() {
        val stylus = event(toolType = MotionEvent.TOOL_TYPE_STYLUS, action = MotionEvent.ACTION_UP)
        val sample = StylusFilter.filter(stylus, viewWidth, viewHeight)
        assertNotNull(sample)
        sample!!
        val packet = PenPacketBuilder.build(sample, 0, 0)
        assertEquals(0, packet.flags and PenFlags.CONTACT)
    }
}
