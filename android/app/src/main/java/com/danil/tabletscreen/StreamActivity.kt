package com.danil.tabletscreen

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.view.Gravity
import android.view.MotionEvent
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.WindowManager
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import com.danil.tabletscreen.input.CoordinateNormalizer
import com.danil.tabletscreen.input.PenPacketBuilder
import com.danil.tabletscreen.input.StylusFilter
import com.danil.tabletscreen.network.PacketListener
import com.danil.tabletscreen.network.SessionClient
import com.danil.tabletscreen.network.SessionState
import com.danil.tabletscreen.network.StateListener
import com.danil.tabletscreen.protocol.DISCOVERY_PORT
import com.danil.tabletscreen.video.FrameAssembler
import com.danil.tabletscreen.video.H264SurfaceDecoder
import java.net.InetAddress
import kotlin.concurrent.thread

/**
 * Экран стрима: SurfaceView с аппаратным декодированием H.264,
 * перехват MotionEvent с абсолютным palm rejection, FLAG_KEEP_SCREEN_ON.
 * Обрыв: до 3 автопопыток переподключения, затем экран «Соединение потеряно».
 */
class StreamActivity : Activity() {
    private lateinit var surfaceView: SurfaceView
    private lateinit var lostView: View

    private var session: SessionClient? = null
    private val assembler = FrameAssembler()
    private var decoder: H264SurfaceDecoder? = null
    private var decoderReady = false
    private var streamThread: Thread? = null
    private var reconnectAttempts = 0

    private val pcAddress by lazy { intent.getSerializableExtra(EXTRA_ADDRESS) as InetAddress }
    private val pcPort by lazy { intent.getIntExtra(EXTRA_PORT, DISCOVERY_PORT) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        hideSystemUi()

        val root = FrameLayout(this)
        surfaceView = SurfaceView(this)
        lostView = buildLostView()
        root.addView(
            surfaceView,
            FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT),
        )
        root.addView(
            lostView,
            FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT),
        )
        setContentView(root)

        surfaceView.holder.addCallback(object : SurfaceHolder.Callback {
            override fun surfaceCreated(holder: SurfaceHolder) = Unit

            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                setupDecoder(holder.surface, width, height)
            }

            override fun surfaceDestroyed(holder: SurfaceHolder) {
                decoder?.release()
                decoder = null
                decoderReady = false
            }
        })

        startSession()
    }

    private fun buildLostView(): View {
        val container = FrameLayout(this).apply { visibility = View.GONE }
        val column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
        }
        column.addView(TextView(this).apply {
            text = getString(R.string.connection_lost)
            gravity = Gravity.CENTER
        })
        column.addView(Button(this).apply {
            text = getString(R.string.find_again)
            setOnClickListener {
                reconnectAttempts = 0
                lostView.visibility = View.GONE
                assembler.reset()
                startSession()
            }
        })
        container.addView(column)
        return container
    }

    private fun setupDecoder(surface: Surface, width: Int, height: Int) {
        val newDecoder = H264SurfaceDecoder(surface)
        decoderReady = newDecoder.setup(width, height)
        decoder = if (decoderReady) newDecoder else null
    }

    private fun startSession() {
        val session = SessionClient(
            pcAddress = pcAddress,
            pcPort = pcPort,
            packetListener = PacketListener { bytes ->
                val frame = assembler.onPacket(bytes) ?: return@PacketListener
                val current = decoder
                if (current != null && decoderReady) {
                    current.submitFrame(frame)
                    current.drainOutput()
                }
            },
            stateListener = StateListener { state -> onSessionState(state) },
        )
        this.session = session
        streamThread = thread(name = "stream-session") {
            session.start()
            while (session === this@StreamActivity.session) {
                if (!session.pump()) break
            }
        }
    }

    private fun onSessionState(state: SessionState) {
        runOnUiThread {
            when (state) {
                SessionState.STREAMING -> {
                    lostView.visibility = View.GONE
                    reconnectAttempts = 0
                }
                SessionState.RECONNECTING -> {
                    reconnectAttempts++
                    if (reconnectAttempts >= SessionClient.MAX_RECONNECT_ATTEMPTS) {
                        lostView.visibility = View.VISIBLE
                    } else {
                        restartSession()
                    }
                }
                else -> Unit
            }
        }
    }

    private fun restartSession() {
        session?.close()
        assembler.reset()
        startSession()
    }

    /** Palm rejection: не-стилус отбрасывается всегда; стилус превращается в PEN-пакет. */
    override fun onTouchEvent(event: MotionEvent): Boolean {
        val sample = StylusFilter.filter(event, surfaceView.width, surfaceView.height) ?: return true
        val normalizedX = CoordinateNormalizer.normalizeX(sample.x, surfaceView.width)
        val normalizedY = CoordinateNormalizer.normalizeY(sample.y, surfaceView.height)
        session?.sendPen(PenPacketBuilder.build(sample, normalizedX, normalizedY))
        return true
    }

    override fun onDestroy() {
        super.onDestroy()
        session?.close()
        session = null
        decoder?.release()
        decoder = null
    }

    private fun hideSystemUi() {
        window.decorView.systemUiVisibility =
            View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY or
            View.SYSTEM_UI_FLAG_FULLSCREEN or
            View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or
            View.SYSTEM_UI_FLAG_LAYOUT_STABLE or
            View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or
            View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
    }

    companion object {
        private const val EXTRA_ADDRESS = "pc_address"
        private const val EXTRA_PORT = "pc_port"

        fun start(context: Context, address: InetAddress, port: Int) {
            context.startActivity(Intent(context, StreamActivity::class.java).apply {
                putExtra(EXTRA_ADDRESS, address)
                putExtra(EXTRA_PORT, port)
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            })
        }
    }
}
