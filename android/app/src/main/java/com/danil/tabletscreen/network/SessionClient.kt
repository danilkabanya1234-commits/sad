package com.danil.tabletscreen.network

import com.danil.tabletscreen.protocol.HeartbeatPacket
import com.danil.tabletscreen.protocol.PacketType
import com.danil.tabletscreen.protocol.PenPacket
import com.danil.tabletscreen.protocol.SessionPacket
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.SocketTimeoutException

/** Состояния сессии из спеки: поиск → подключение → стрим → обрыв. */
enum class SessionState {
    DISCOVERING,
    CONNECTING,
    STREAMING,
    RECONNECTING,
    LOST,
}

/** Событие приёма: сырой UDP-пакет (VIDEO или нераспознанное). */
fun interface PacketListener {
    fun onPacket(bytes: ByteArray)
}

/** Событие смены состояния сессии. */
fun interface StateListener {
    fun onStateChange(state: SessionState)
}

/**
 * UDP-сессия с одним ПК: отправка PEN и HEARTBEAT, приём VIDEO и HEARTBEAT.
 * При потере связи (нет двух подряд HEARTBEAT за [heartbeatTimeoutMs]) сообщает
 * RECONNECTING — владелец решает, сколько попыток осталось (спека: 3, затем LOST).
 */
class SessionClient(
    private val pcAddress: InetAddress,
    private val pcPort: Int,
    private val heartbeatIntervalMs: Long = 1000,
    private val heartbeatTimeoutMs: Long = 3000,
    private val packetListener: PacketListener,
    private val stateListener: StateListener,
) {
    private var socket: DatagramSocket? = null
    private var lastHeartbeatSent: Long = 0
    private var lastHeartbeatReceived: Long = 0
    private var nonce: Int = 0

    /** Открывает сокет и шлёт CONNECT. */
    fun start() {
        socket = DatagramSocket().also { it.soTimeout = RECEIVE_TIMEOUT_MS }
        lastHeartbeatReceived = System.currentTimeMillis()
        stateListener.onStateChange(SessionState.CONNECTING)
        sendSession(PacketType.CONNECT)
        stateListener.onStateChange(SessionState.STREAMING)
    }

    fun sendPen(packet: PenPacket) {
        send(packet.encode())
    }

    /**
     * Один шаг приёма: читает всё накопленное, HEARTBEAT гасит таймаут,
     * остальное уходит в [packetListener]. Возвращает false, если связь потеряна.
     */
    fun pump(): Boolean {
        val sock = socket ?: return false
        val buffer = ByteArray(MAX_PACKET_SIZE)
        while (true) {
            val packet = DatagramPacket(buffer, buffer.size)
            try {
                sock.receive(packet)
            } catch (_: SocketTimeoutException) {
                break
            }
            val bytes = packet.data.copyOf(packet.length)
            if (HeartbeatPacket.decode(bytes) != null) {
                lastHeartbeatReceived = System.currentTimeMillis()
            } else {
                packetListener.onPacket(bytes)
            }
        }
        maybeSendHeartbeat()
        return alive()
    }

    /** Сообщает обрыв и сбрасывает таймер — после переподключения владелец вызывает [start]. */
    fun markReconnecting() {
        stateListener.onStateChange(SessionState.RECONNECTING)
        lastHeartbeatReceived = System.currentTimeMillis()
    }

    fun close() {
        runCatching { sendSession(PacketType.BYE) }
        socket?.close()
        socket = null
    }

    private fun alive(): Boolean {
        if (System.currentTimeMillis() - lastHeartbeatReceived > heartbeatTimeoutMs) {
            stateListener.onStateChange(SessionState.RECONNECTING)
            return false
        }
        return true
    }

    private fun maybeSendHeartbeat() {
        val now = System.currentTimeMillis()
        if (now - lastHeartbeatSent >= heartbeatIntervalMs) {
            send(HeartbeatPacket(nonce++).encode())
            lastHeartbeatSent = now
        }
    }

    private fun sendSession(type: PacketType) {
        send(SessionPacket(type, sessionKey = 0).encode())
    }

    private fun send(bytes: ByteArray) {
        val sock = socket ?: return
        sock.send(DatagramPacket(bytes, bytes.size, pcAddress, pcPort))
    }

    companion object {
        const val MAX_PACKET_SIZE: Int = 65536
        const val MAX_RECONNECT_ATTEMPTS: Int = 3
        private const val RECEIVE_TIMEOUT_MS = 50
    }
}
