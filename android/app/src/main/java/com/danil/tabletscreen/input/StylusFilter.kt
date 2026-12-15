package com.danil.tabletscreen.input

import android.view.MotionEvent

/** Отдельные поля стилуса, готовые к упаковке в PEN-пакет. */
data class StylusSample(
    val x: Float,
    val y: Float,
    val pressure: Float,
    val tiltX: Int,
    val tiltY: Int,
    val contact: Boolean,
    val buttonPrimary: Boolean,
    val eraser: Boolean,
)

/**
 * Абсолютный palm rejection из спеки: событие живёт, только если его toolType —
 * TOOL_TYPE_STYLUS. Пальцы, ладони (TOOL_TYPE_FINGER), мышь и всё прочее
 * отбрасываются всегда и безусловно, без настройки в UI.
 */
object StylusFilter {
    /**
     * Возвращает выборку стилуса из события или null, если событие не от стилуса.
     * [viewWidth]/[viewHeight] — размер SurfaceView для нормализации координат.
     */
    fun filter(event: MotionEvent, viewWidth: Int, viewHeight: Int): StylusSample? {
        if (event.getToolType(0) != MotionEvent.TOOL_TYPE_STYLUS) return null
        return StylusSample(
            x = event.x,
            y = event.y,
            pressure = event.pressure,
            tiltX = tiltFromOrientation(event.orientation),
            tiltY = 0,
            contact = event.actionMasked == MotionEvent.ACTION_DOWN ||
                event.actionMasked == MotionEvent.ACTION_MOVE,
            buttonPrimary = event.buttonState and MotionEvent.BUTTON_STYLUS_PRIMARY != 0,
            eraser = event.getToolType(0) == MotionEvent.TOOL_TYPE_STYLUS &&
                (event.buttonState and MotionEvent.BUTTON_STYLUS_SECONDARY != 0),
        )
    }

    /**
     * Android отдаёт orientation как угол стилуса относительно вертикали в радианах
     * (-PI/2..PI/2). В протоколе tiltX/tiltY в градусах; tiltY из orientation
     * не восстанавливается — он приходит через AXIS_TILT, которого у большинства
     * перьев нет, поэтому tiltY всегда 0.
     */
    fun tiltFromOrientation(orientationRadians: Float): Int {
        val degrees = Math.toDegrees(orientationRadians.toDouble())
        return degrees.toInt().coerceIn(-90, 90)
    }
}
