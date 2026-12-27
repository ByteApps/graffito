package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CopyOnWriteArrayList
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ContactsAction
import uniffi.graffito_shell.HomeAction
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.SettingsAction

/**
 * The Wave 3 gate on the REAL shell: switch network, configure a Bitcoin Core node with credentials,
 * and see the node's health. The node is a fake JSON-RPC server inside this test (loopback, answering
 * the health probe only), so no real node and no real credential is involved; the user name and
 * password are made-up fixtures. The server records the Authorization header of each request, which is
 * how the test proves the credentials the user typed are the ones the shell sent, without printing them.
 *
 * Same guards as the other real-mode tests ([RealEnv]): regtest, a private data dir, the key and its
 * keystore alias created by the run are deleted afterwards. The password is first kept for this session
 * only (the "Remember" switch is turned off), then saved in the keystore and removed again at the end.
 */
class WaveThreeRealModeTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private var dataDir: java.io.File? = null
    private var node: FakeCoreNode? = null

    @Before fun start() {
        RealEnv.requireNoKey()
        RealEnv.startCapture()
        node = FakeCoreNode(user = USER, pass = PASS).also { it.start() }
        dataDir = RealEnv.newDataDir().also { RealEnv.acceptTerms(it) }
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.realIntent(dataDir!!.absolutePath)).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: real-mode data dir, a relaunch would not start from the same state
        rule.waitUntil(WAIT_MS) { model.ready.value && model.app.route() == Route.ONBOARDING }
    }

    @After fun stop() {
        scenario?.close()
        node?.stop()
        RealEnv.endRun()
        dataDir?.let { RealEnv.deleteTree(it) }
    }

    private fun waitRoute(r: Route) {
        rule.waitUntil(WAIT_MS) { model.views.value?.ui?.screen == r && rule.onAllNodesWithTag(Ids.screen(r)).fetchSemanticsNodes().size == 1 }
        rule.waitForIdle()
    }

    private fun tap(tag: String) {
        val n = rule.onNodeWithTag(tag)
        try { n.performScrollTo() } catch (e: AssertionError) { }
        n.settledClick(rule)
    }

    private fun textOf(tag: String): String = rule.onNodeWithTag(tag, useUnmergedTree = true).fetchSemanticsNode().config
        .getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""

    private fun choose(title: String, option: String, tag: String) {
        rule.onNodeWithText(title).performScrollTo().settledClick(rule)
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(hasTestTag(tag) and hasText(option)).fetchSemanticsNodes().isNotEmpty() }
        rule.onNode(hasTestTag(tag) and hasText(option)).settledClick(rule)
    }

    @Test fun quantumKeysOpenedFromANoteToMyselfGoesBackToTheDraft() {
        tap(Ids.DOOR_IMPORT)
        waitRoute(Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.claimKey("WaveThreeRealModeTest", RealEnv.ABANDON))
        rule.waitUntil(WAIT_MS) { rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        tap(Ids.IMPORT_CONFIRM)
        rule.useItAnyway()
        waitRoute(Route.NOTEBOOKS)
        tap(Ids.notebookRow(0))
        waitRoute(Route.HOME)
        model.dispatch(Action.Home(HomeAction.ComposeOpen))
        waitRoute(Route.CONTACTS)
        model.dispatch(Action.Contacts(ContactsAction.PickContact("self")))
        waitRoute(Route.COMPOSE)
        rule.onNodeWithTag(Ids.COMPOSE_TEXT).performTextInput("kept draft")
        rule.waitUntil(WAIT_MS) { model.app.compose().composeText == "kept draft" }
        // What the lost key's button on the quantum sheet sends (no lost key can be made here).
        model.dispatch(Action.Settings(SettingsAction.OpenPqKeys))
        waitRoute(Route.QUANTUM_KEYS)
        tap(Ids.NAV_BACK)
        waitRoute(Route.COMPOSE)
        assertEquals("kept draft", rule.onNodeWithTag(Ids.COMPOSE_TEXT).fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text)
        assertEquals("", model.app.compose().sheetKind)
    }

    /** Settings, Contacts, a typed address, Save, the row, Remove, and back: every step is a tap. */
    @Test fun aContactIsAddedEditedAndRemovedFromSettings() {
        tap(Ids.DOOR_IMPORT)
        waitRoute(Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.claimKey("WaveThreeRealModeTest", RealEnv.ABANDON))
        rule.waitUntil(WAIT_MS) { rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        tap(Ids.IMPORT_CONFIRM)
        rule.useItAnyway()
        waitRoute(Route.NOTEBOOKS)
        tap(Ids.TAB_SETTINGS)
        waitRoute(Route.SETTINGS)
        // An unfinished edit that the shell refuses is refused before Contacts opens, so nothing is said there.
        rule.onNodeWithTag(Ids.SET_EXPLORER_CUSTOM).performScrollTo().performTextReplacement("https://name@explorer.example")
        val from = RealEnv.cbLines().size  // the capture runs on from test to test
        tap(Ids.OPEN_CONTACTS)
        waitRoute(Route.CONTACTS)
        waitText("No contacts yet")
        fun logged(what: String) = RealEnv.cbLines().drop(from).indexOfFirst { it.contains(what) }
        rule.waitUntil(WAIT_MS) { logged("set-explorer-custom err=") >= 0 && logged("open-contacts") >= 0 }
        assertTrue("the edit goes first", logged("set-explorer-custom err=") < logged("open-contacts"))
        assertEquals("", model.app.ui().status)

        // Not saved yet: a new contact, in the list only after Save.
        rule.onNodeWithText("Bitcoin address").performScrollTo().performTextReplacement(CONTACT)
        rule.waitUntil(WAIT_MS) { model.app.ui().contactInput == CONTACT }
        tap(Ids.PICK_CONTACT)
        waitText("New contact")
        assertTrue("nobody is added before Save", model.app.ui().contacts.isEmpty())
        rule.onNodeWithTag(Ids.MODAL_RENAME_ADDRESS_FIELD).performTextReplacement("Carol")
        tap(Ids.SAVE_RENAME)
        rule.waitUntil(WAIT_MS) { model.app.ui().contacts.map { it.address to it.name } == listOf(CONTACT to "Carol") }
        waitRoute(Route.CONTACTS)

        // The row's tap edits what is saved, and starts no note.
        tap(Ids.contactRow(0))
        waitText("Edit contact")
        tap(Ids.CANCEL_RENAME)
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.MODAL_RENAME_ADDRESS).fetchSemanticsNodes().isEmpty() }
        waitRoute(Route.CONTACTS)

        rule.onNodeWithContentDescription("Contact options").performScrollTo().settledClick(rule)
        tap(Ids.CONFIRM_REMOVE)
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.REMOVE_CONTACT).fetchSemanticsNodes().size == 1 }
        tap(Ids.REMOVE_CONTACT)
        waitText("No contacts yet")
        tap(Ids.NAV_BACK)
        waitRoute(Route.SETTINGS)
    }

    private fun waitText(text: String) =
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithText(text).fetchSemanticsNodes().size == 1 }

    @Test fun switchNetworkConfigureACoreNodeWithCredentialsAndSeeItsHealth() {
        // A key first: import the public test phrase through the native import screen.
        tap(Ids.DOOR_IMPORT)
        waitRoute(Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.claimKey("WaveThreeRealModeTest", RealEnv.ABANDON))
        rule.waitUntil(WAIT_MS) { rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        tap(Ids.IMPORT_CONFIRM)
        rule.useItAnyway()
        waitRoute(Route.NOTEBOOKS)
        tap(Ids.TAB_SETTINGS)
        waitRoute(Route.SETTINGS)

        // Switch network: regtest, testnet4, and back (every network keeps its own node setting).
        assertEquals("regtest", textOf(Ids.SETTINGS_NETWORK))
        choose("Network", "testnet4", Ids.SET_NETWORK)
        rule.waitUntil(WAIT_MS) { textOf(Ids.SETTINGS_NETWORK) == "testnet4" }
        assertEquals("testnet4", model.app.settings().settingsNetwork)
        choose("Network", "regtest", Ids.SET_NETWORK)
        rule.waitUntil(WAIT_MS) { textOf(Ids.SETTINGS_NETWORK) == "regtest" }
        waitRoute(Route.SETTINGS)

        // Bitcoin Core: the dropdown row, then the address, user and password.
        choose("Bitcoin node", "Bitcoin Core", Ids.SET_NODE_PRESET)
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.NODE_PASS_FIELD).fetchSemanticsNodes().size == 1 }
        // Session only at first: nothing is written to the keystore yet.
        tap(Ids.SET_NODE_CORE_SAVE_CREDS)
        rule.waitUntil(WAIT_MS) { !model.app.settings().nodeCoreSaveCreds }
        rule.onNodeWithTag(Ids.NODE_ADDRESS_FIELD).performScrollTo().performTextReplacement("127.0.0.1:${node!!.port}")
        rule.onNodeWithTag(Ids.NODE_USER_FIELD).performScrollTo().performTextReplacement(USER)
        rule.onNodeWithTag(Ids.NODE_PASS_FIELD).performScrollTo().performTextReplacement(PASS)
        // The password field is masked: what it shows is not the password.
        val shown = rule.onNodeWithTag(Ids.NODE_PASS_FIELD).fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text.orEmpty()
        assertFalse("the password is masked", shown.contains(PASS))
        tap(Ids.SET_NODE_CORE_CREDS)

        // Health OK: "Connected · block N" (no warning), read from the node the shell probed.
        rule.waitUntil(30_000) { model.app.settings().nodeHealthText.startsWith("Connected") }
        rule.onNodeWithTag(Ids.NODE_HEALTH).performScrollTo()
        assertEquals("Connected · block 4,603", textOf(Ids.NODE_HEALTH))
        assertFalse("no warning", model.app.ui().nodeHealthWarn)
        // The stored address is the plain host:port; the shell sent the typed credentials, once the user hit Save.
        assertEquals("127.0.0.1:${node!!.port}", model.app.ui().nodeAddressText)
        val expected = "Basic " + android.util.Base64.encodeToString("$USER:$PASS".toByteArray(), android.util.Base64.NO_WRAP)
        assertTrue("the node saw the credentials", node!!.authorizations.contains(expected))
        // Nothing the shell logged names the password.
        assertFalse(RealEnv.cbLines().any { it.contains(PASS) })
        TestEnv.screenshot("w3-real-core-health.png")
        aSavedLoginStaysWithItsNode(expected)
    }

    /** The login saved in the phone's key storage is read back from there, and a second node never gets it. */
    private fun aSavedLoginStaysWithItsNode(first: String) {
        val second = FakeCoreNode(user = USER2, pass = PASS2).also { it.start() }
        try {
            tap(Ids.SET_NODE_CORE_SAVE_CREDS)
            rule.waitUntil(WAIT_MS) { model.app.settings().nodeCoreSaveCreds }
            // Settings opened again shows what the key storage holds.
            tap(Ids.TAB_NOTES)
            waitRoute(Route.NOTEBOOKS)
            tap(Ids.TAB_SETTINGS)
            waitRoute(Route.SETTINGS)
            rule.waitUntil(WAIT_MS) { model.app.settings().nodeCoreUser == USER }
            assertTrue("the saved password is read back", model.app.settings().nodeCorePass.reveal() == PASS)

            rule.onNodeWithTag(Ids.NODE_ADDRESS_FIELD).performScrollTo().performTextReplacement("127.0.0.1:${second.port}")
            rule.onNodeWithTag(Ids.NODE_USER_FIELD).performScrollTo().performTextReplacement(USER2)
            rule.onNodeWithTag(Ids.NODE_PASS_FIELD).performScrollTo().performTextReplacement(PASS2)
            tap(Ids.SET_NODE_CORE_CREDS)
            rule.waitUntil(30_000) { second.authorizations.isNotEmpty() && model.app.settings().nodeHealthText.startsWith("Connected") }
            val other = "Basic " + android.util.Base64.encodeToString("$USER2:$PASS2".toByteArray(), android.util.Base64.NO_WRAP)
            assertTrue("the second node saw only its own login", second.authorizations.all { it == other })
            assertTrue("the first node saw only its own login", node!!.authorizations.all { it == first })
            assertFalse(RealEnv.cbLines().any { it.contains(PASS) || it.contains(PASS2) })
        } finally {
            // Off removes the login from the key storage.
            model.dispatch(Action.Settings(SettingsAction.SetNodeCoreSaveCreds(false)))
            rule.waitUntil(WAIT_MS) { !model.app.settings().nodeCoreSaveCreds }
            second.stop()
        }
    }

    companion object {
        /** A regtest address that is nobody's here. */
        const val CONTACT = "bcrt1p90h6z3p36n9hrzy7580h5l429uwchyg8uc9sz4jwzhdtuhqdl5eqkcyx0f"
        // Made-up fixtures, never a real credential.
        const val USER = "w3-fixture-user"
        const val PASS = "w3-fixture-pass-not-real"
        const val USER2 = "w3-second-user"
        const val PASS2 = "w3-second-pass-not-real"
    }
}

/**
 * A just-enough Bitcoin Core JSON-RPC server on loopback: it requires HTTP basic auth, answers the
 * health probe's three calls with a healthy node at tip 4603, and answers everything else with an RPC
 * error. It records the Authorization header of every request.
 */
class FakeCoreNode(private val user: String, private val pass: String) {
    private val server = ServerSocket(0, 8, InetAddress.getByName("127.0.0.1"))
    val port: Int get() = server.localPort
    val authorizations = CopyOnWriteArrayList<String>()
    @Volatile private var running = true

    fun start() {
        Thread({
            while (running) {
                val s = try { server.accept() } catch (e: Exception) { return@Thread }
                Thread({ handle(s) }, "fake-core-conn").apply { isDaemon = true; start() }
            }
        }, "fake-core").apply { isDaemon = true; start() }
    }

    fun stop() { running = false; runCatching { server.close() } }

    private fun handle(s: Socket): Unit = s.use {
        val input = s.getInputStream().buffered()
        fun line(): String? {
            val sb = StringBuilder()
            while (true) {
                val c = input.read()
                if (c < 0) return if (sb.isEmpty()) null else sb.toString()
                if (c == '\n'.code) return sb.toString().trimEnd('\r')
                sb.append(c.toChar())
            }
        }
        while (running) {
            line() ?: return
            var length = 0
            var auth = ""
            while (true) {
                val h = line() ?: return
                if (h.isEmpty()) break
                val (k, v) = h.split(":", limit = 2).let { it[0].lowercase() to it.getOrElse(1) { "" }.trim() }
                if (k == "content-length") length = v.toInt()
                if (k == "authorization") auth = v
            }
            val body = ByteArray(length).also { var n = 0; while (n < length) { val r = input.read(it, n, length - n); if (r < 0) return; n += r } }
            authorizations += auth
            val ok = auth == "Basic " + android.util.Base64.encodeToString("$user:$pass".toByteArray(), android.util.Base64.NO_WRAP)
            val method = runCatching { JSONObject(String(body)).getString("method") }.getOrDefault("")
            val (status, payload) = if (!ok) {
                "401 Unauthorized" to ""
            } else when (method) {
                "getblockchaininfo" -> "200 OK" to """{"result":{"chain":"regtest","blocks":4603,"pruned":false,"initialblockdownload":false},"error":null,"id":1}"""
                "getindexinfo" -> "200 OK" to """{"result":{"txindex":{"synced":true,"best_block_height":4603}},"error":null,"id":1}"""
                "getwalletinfo" -> "200 OK" to """{"result":{"scanning":false},"error":null,"id":1}"""
                else -> "500 Internal Server Error" to """{"result":null,"error":{"code":-32601,"message":"not supported by the test node"},"id":1}"""
            }
            val bytes = payload.toByteArray()
            s.getOutputStream().apply {
                write("HTTP/1.1 $status\r\nContent-Type: application/json\r\nContent-Length: ${bytes.size}\r\n\r\n".toByteArray())
                write(bytes); flush()
            }
        }
    }
}
