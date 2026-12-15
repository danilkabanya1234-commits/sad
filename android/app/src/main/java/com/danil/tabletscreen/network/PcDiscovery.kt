package com.danil.tabletscreen.network

import com.danil.tabletscreen.protocol.AnnouncePacket
import com.danil.tabletscreen.protocol.HelloPacket
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.SocketTimeoutException

/** Найденный ПК. */
data class DiscoveredPc(
    val address: InetAddress,
    val name: String,
    val screenWidth: Int,
    val screenHeight: Int,
    val videoPort: Int,
)

/** Результат ручного подключения по IP. */
sealed interface ManualDiscoveryResult {
    data class Found(val pc: DiscoveredPc) : ManualDiscoveryResult
    data object Timeout : ManualDiscoveryResult
    data object InvalidIp : ManualDiscoveryResult
}

/**
 * Автообнаружение ПК: шлёт HELLO в UDP broadcast на порт 48770,
 * собирает ANNOUNCE-ответы. Чистая сетевая логика без Android-зависимостей.
 */
class PcDiscovery(
    private val tabletName: String,
    private val discoveryPort: Int,
) {
    /** Один цикл: HELLO в broadcast, сбор ANNOUNCE [timeoutMs] мс. */
    fun discoverOnce(timeoutMs: Int): List<DiscoveredPc> {
        val found = LinkedHashMap<String, DiscoveredPc>()
        DatagramSocket().use { socket ->
            socket.broadcast = true
            socket.soTimeout = timeoutMs
            val hello = HelloPacket(tabletName).encode()
            val broadcast = InetAddress.getByName("255.255.255.255")
            socket.send(DatagramPacket(hello, hello.size, broadcast, discoveryPort))

            val buffer = ByteArray(MAX_PACKET_SIZE)
            val deadline = System.currentTimeMillis() + timeoutMs
            while (true) {
                val remaining = (deadline - System.currentTimeMillis()).toInt()
                if (remaining <= 0) break
                socket.soTimeout = remaining
                val packet = DatagramPacket(buffer, buffer.size)
                try {
                    socket.receive(packet)
                } catch (_: SocketTimeoutException) {
                    break
                }
                val announce = AnnouncePacket.decode(packet.data.copyOf(packet.length)) ?: continue
                val key = "${packet.address.hostAddress}:$discoveryPort"
                found[key] = DiscoveredPc(
                    address = packet.address,
                    name = announce.pcName,
                    screenWidth = announce.screenWidth,
                    screenHeight = announce.screenHeight,
                    videoPort = announce.videoPort,
                )
            }
        }
        return found.values.toList()
    }

    /** Ручное подключение: HELLO конкретному IP, один ANNOUNCE ждём [timeoutMs] мс. */
    fun discoverAt(ip: String, timeoutMs: Int): ManualDiscoveryResult {
        val address = try {
            InetAddress.getByName(ip.trim())
        } catch (_: Exception) {
            return ManualDiscoveryResult.InvalidIp
        }
        DatagramSocket().use { socket ->
            socket.broadcast = true
            socket.soTimeout = timeoutMs
            val hello = HelloPacket(tabletName).encode()
            socket.send(DatagramPacket(hello, hello.size, address, discoveryPort))
            val buffer = ByteArray(MAX_PACKET_SIZE)
            val packet = DatagramPacket(buffer, buffer.size)
            return try {
                socket.receive(packet)
                val announce = AnnouncePacket.decode(packet.data.copyOf(packet.length))
                    ?: return ManualDiscoveryResult.Timeout
                ManualDiscoveryResult.Found(
                    DiscoveredPc(
                        address = packet.address,
                        name = announce.pcName,
                        screenWidth = announce.screenWidth,
                        screenHeight = announce.screenHeight,
                        videoPort = announce.videoPort,
                    )
                )
            } catch (_: SocketTimeoutException) {
                ManualDiscoveryResult.Timeout
            }
        }
    }

    companion object {
        const val MAX_PACKET_SIZE: Int = 65536
    }
}
