package com.danil.tabletscreen

import android.content.Context
import com.danil.tabletscreen.network.DiscoveredPc
import java.net.InetAddress

/** Запоминание последнего успешного ПК: адрес и порт в SharedPreferences. */
class LastPcStore(context: Context) {
    private val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    fun save(address: InetAddress, port: Int, name: String) {
        prefs.edit()
            .putString(KEY_ADDRESS, address.hostAddress)
            .putInt(KEY_PORT, port)
            .putString(KEY_NAME, name)
            .apply()
    }

    /** Последний ПК или null, если его ещё не было. */
    fun load(): DiscoveredPc? {
        val address = prefs.getString(KEY_ADDRESS, null) ?: return null
        val port = prefs.getInt(KEY_PORT, -1)
        if (port <= 0) return null
        val name = prefs.getString(KEY_NAME, "") ?: ""
        return try {
            DiscoveredPc(
                address = InetAddress.getByName(address),
                name = name,
                screenWidth = 0,
                screenHeight = 0,
                videoPort = port,
            )
        } catch (_: Exception) {
            null
        }
    }

    fun clear() {
        prefs.edit().clear().apply()
    }

    private companion object {
        const val PREFS_NAME = "tablet_screen"
        const val KEY_ADDRESS = "last_pc_address"
        const val KEY_PORT = "last_pc_port"
        const val KEY_NAME = "last_pc_name"
    }
}
