package com.byteapps.graffito

import java.net.InetSocketAddress
import java.net.Socket
import org.json.JSONArray
import org.json.JSONObject

/**
 * A minimal JSON-RPC client for the throwaway regtest node `scripts/native-verify.sh` starts for the android step
 * (`regtest-node.sh`: loopback, random RPC password, stopped with the run). The port reaches the emulator through
 * `adb reverse`. It speaks HTTP over a plain socket, so the app's cleartext policy is not involved. The password is
 * never printed or put in a message.
 */
class RegtestRpc(private val port: Int, private val user: String, private val pass: String) {
    /** One call, on the node (`wallet == null`) or on a wallet. Throws with the node's message on an RPC error. */
    fun call(method: String, vararg params: Any, wallet: String? = null): Any? {
        val body = JSONObject().put("jsonrpc", "1.0").put("id", "t").put("method", method).put("params", JSONArray(params.toList())).toString()
        val path = if (wallet == null) "/" else "/wallet/$wallet"
        val auth = android.util.Base64.encodeToString("$user:$pass".toByteArray(), android.util.Base64.NO_WRAP)
        Socket().use { s ->
            s.connect(InetSocketAddress("127.0.0.1", port), 10_000)
            s.soTimeout = 120_000
            val out = s.getOutputStream()
            val payload = body.toByteArray()
            out.write(("POST $path HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Basic $auth\r\nContent-Type: application/json\r\n" +
                "Content-Length: ${payload.size}\r\nConnection: close\r\n\r\n").toByteArray())
            out.write(payload); out.flush()
            val text = s.getInputStream().readBytes().toString(Charsets.UTF_8)
            val json = JSONObject(text.substringAfter("\r\n\r\n"))
            if (!json.isNull("error")) throw AssertionError("node rpc $method failed: ${json.getJSONObject("error").optString("message")}")
            return json.opt("result")
        }
    }

    fun mine(n: Int = 1) {
        val addr = call("getnewaddress", "", "bech32m", wallet = WALLET) as String
        call("generatetoaddress", n, addr)
    }

    /** Send [sats] from the node's own wallet to [address]. */
    fun fund(address: String, sats: Long): String {
        val btc = String.format(java.util.Locale.US, "%.8f", sats / 100_000_000.0)
        return call("sendtoaddress", address, btc.toDouble(), wallet = WALLET) as String
    }

    /** A fresh taproot address of the node's own wallet: somewhere outside the app to send to. */
    fun newAddress(): String = call("getnewaddress", "", "bech32m", wallet = WALLET) as String

    /** Sats the node's wallet has received at [address] in at least [minConf] confirmations. */
    fun receivedSats(address: String, minConf: Int = 1): Long =
        Math.round((call("getreceivedbyaddress", address, minConf, wallet = WALLET) as Number).toDouble() * 100_000_000.0)

    fun rawTx(txid: String): JSONObject = call("getrawtransaction", txid, true) as JSONObject

    /** A fresh descriptor wallet that holds its own keys (an "other device" for the external-wallet gate). */
    fun createWallet(name: String) {
        // createwallet(name, disable_private_keys, blank, passphrase, avoid_reuse, descriptors)
        call("createwallet", name, false, false, "", false, true)
    }

    /** The wallet's first taproot receive address. */
    fun newAddress(wallet: String): String = call("getnewaddress", "", "bech32m", wallet = wallet) as String

    /** The wallet's active receive descriptor for [type] ("tr", "wpkh", ...), public keys only, without the checksum. */
    fun receiveDescriptor(wallet: String, type: String = "tr"): String {
        val all = (call("listdescriptors", wallet = wallet) as JSONObject).getJSONArray("descriptors")
        for (i in 0 until all.length()) {
            val d = all.getJSONObject(i)
            val desc = d.getString("desc")
            if (desc.startsWith("$type(") && d.optBoolean("active") && !d.optBoolean("internal")) return desc.substringBefore('#')
        }
        throw AssertionError("wallet $wallet has no active receive $type descriptor")
    }

    /** What the wallet would sign, signed but NOT finalized (a signer's reply): the PSBT text. */
    fun signPsbt(wallet: String, psbt: String): String {
        // walletprocesspsbt(psbt, sign, sighashtype, bip32derivs, finalize)
        val r = call("walletprocesspsbt", psbt, true, "DEFAULT", true, false, wallet = wallet) as JSONObject
        return r.getString("psbt")
    }

    /** The wallet's spendable balance in sats (confirmed and unconfirmed). */
    fun balanceSats(wallet: String): Long {
        val r = call("getbalances", wallet = wallet) as JSONObject
        val mine = r.getJSONObject("mine")
        return Math.round((mine.getDouble("trusted") + mine.getDouble("untrusted_pending")) * 100_000_000.0)
    }

    /** Send everything in [wallet] to the node wallet, then unload it: the throwaway wallet leaves nothing behind. */
    fun sweepBackAndUnload(wallet: String) {
        runCatching {
            val back = call("getnewaddress", "", "bech32m", wallet = WALLET) as String
            call("sendall", JSONArray().put(back), wallet = wallet)
            mine(1)
        }
        runCatching { call("unloadwallet", wallet) }
    }

    companion object {
        const val WALLET = "testwallet"

        /** The node of this run, or null when the run has none (a plain `connectedDebugAndroidTest`). */
        fun fromArguments(): RegtestRpc? {
            val a = androidx.test.platform.app.InstrumentationRegistry.getArguments()
            val port = a.getString("node_port")?.toIntOrNull() ?: return null
            val user = a.getString("node_user") ?: return null
            val pass = a.getString("node_pass") ?: return null
            return RegtestRpc(port, user, pass)
        }
    }
}
