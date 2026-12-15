package com.danil.tabletscreen

import android.app.Activity
import android.os.Bundle
import android.view.View
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.EditText
import android.widget.ListView
import android.widget.TextView
import android.widget.Toast
import com.danil.tabletscreen.network.DiscoveredPc
import com.danil.tabletscreen.network.ManualDiscoveryResult
import com.danil.tabletscreen.network.PcDiscovery
import com.danil.tabletscreen.protocol.DISCOVERY_PORT

/**
 * Единственный экран подключения: список найденных ПК + поле ручного ввода IP.
 * Последний успешный ПК подключается автоматически при старте.
 */
class ConnectActivity : Activity() {
    private lateinit var discovery: PcDiscovery
    private lateinit var lastPcStore: LastPcStore

    private lateinit var statusView: TextView
    private lateinit var pcList: ListView
    private lateinit var ipInput: EditText
    private lateinit var connectManualButton: Button
    private lateinit var refreshButton: Button

    @Volatile private var foundPcs: List<DiscoveredPc> = emptyList()
    @Volatile private var busy = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        hideSystemUi()
        setContentView(R.layout.activity_connect)

        discovery = PcDiscovery(tabletName(), DISCOVERY_PORT)
        lastPcStore = LastPcStore(this)

        statusView = findViewById(R.id.status)
        pcList = findViewById(R.id.pc_list)
        ipInput = findViewById(R.id.ip_input)
        connectManualButton = findViewById(R.id.connect_manual)
        refreshButton = findViewById(R.id.refresh)

        pcList.setOnItemClickListener { _, _, position, _ -> connectTo(foundPcs[position]) }
        connectManualButton.setOnClickListener { connectManual() }
        refreshButton.setOnClickListener { startDiscovery() }

        autoConnectLastPc()
    }

    override fun onResume() {
        super.onResume()
        hideSystemUi()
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

    private fun tabletName(): String = android.os.Build.MODEL ?: "Android tablet"

    private fun autoConnectLastPc() {
        val last = lastPcStore.load() ?: run {
            startDiscovery()
            return
        }
        val host = last.address.hostAddress ?: ""
        statusView.text = getString(R.string.connecting_to, last.name.ifEmpty { host })
        busy = true
        Thread {
            val result = discovery.discoverAt(host, DISCOVERY_TIMEOUT_MS)
            runOnUiThread {
                busy = false
                when (result) {
                    is ManualDiscoveryResult.Found -> connectTo(result.pc)
                    else -> startDiscovery()
                }
            }
        }.start()
    }

    private fun startDiscovery() {
        if (busy) return
        statusView.text = getString(R.string.searching)
        refreshButton.isEnabled = false
        busy = true
        Thread {
            val pcs = discovery.discoverOnce(DISCOVERY_TIMEOUT_MS)
            runOnUiThread {
                busy = false
                refreshButton.isEnabled = true
                foundPcs = pcs
                if (pcs.isEmpty()) {
                    statusView.text = getString(R.string.no_pcs_found)
                    pcList.adapter = null
                } else {
                    statusView.text = getString(R.string.found_pcs, pcs.size)
                    pcList.adapter = ArrayAdapter(
                        this@ConnectActivity,
                        android.R.layout.simple_list_item_1,
                        pcs.map { "${it.name} (${it.address.hostAddress})" },
                    )
                }
            }
        }.start()
    }

    private fun connectManual() {
        if (busy) return
        val ip = ipInput.text.toString().trim()
        if (ip.isEmpty()) {
            Toast.makeText(this, R.string.enter_ip, Toast.LENGTH_SHORT).show()
            return
        }
        statusView.text = getString(R.string.connecting_to, ip)
        busy = true
        Thread {
            val result = discovery.discoverAt(ip, DISCOVERY_TIMEOUT_MS)
            runOnUiThread {
                busy = false
                when (result) {
                    is ManualDiscoveryResult.Found -> connectTo(result.pc)
                    ManualDiscoveryResult.Timeout -> statusView.text = getString(R.string.no_response_from, ip)
                    ManualDiscoveryResult.InvalidIp -> statusView.text = getString(R.string.invalid_ip)
                }
            }
        }.start()
    }

    private fun connectTo(pc: DiscoveredPc) {
        lastPcStore.save(pc.address, pc.videoPort, pc.name)
        StreamActivity.start(this, pc.address, pc.videoPort)
    }

    private companion object {
        const val DISCOVERY_TIMEOUT_MS = 3000
    }
}
