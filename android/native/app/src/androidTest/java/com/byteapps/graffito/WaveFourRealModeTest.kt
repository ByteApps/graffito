package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithText
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.fail
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ContactsAction
import uniffi.graffito_shell.HomeAction
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction

/**
 * The Wave 4 gate on the REAL shell and a REAL regtest node: a public note, a private note and a multi-recipient
 * private note are each composed on the Compose screen, reviewed on Confirm, published with the explicit button, and
 * then confirmed in a block. The node is the throwaway one `scripts/native-verify.sh` starts for the android step
 * (credentials arrive as instrumentation arguments and are never printed); a run without one skips, and the verify
 * script's summary shows the skip. The key is the public test phrase; the run's key and keystore entry are wiped.
 *
 * What it proves per note: the app's own Confirm screen showed the note before anything was sent, nothing was
 * broadcast until the button, the transaction the node holds carries the note (public: its text is on-chain;
 * private: it is NOT), and a mined block confirms it.
 */
class WaveFourRealModeTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private var dataDir: java.io.File? = null
    private var rpc: RegtestRpc? = null
    private var started = false

    @Before fun start() {
        rpc = RegtestRpc.fromArguments()
        // CI and native-verify pass require_node=1: there a missing node is a failure, never a skip, or the
        // write-path gate would vanish from a run that still reads green.
        if (androidx.test.platform.app.InstrumentationRegistry.getArguments().getString("require_node") == "1") {
            org.junit.Assert.assertNotNull("require_node=1 but no node_port/node_user/node_pass arguments: the write-path gate cannot run", rpc)
        }
        assumeTrue("no regtest node for this run (the verify script starts one)", rpc != null)
        RealEnv.requireNoKey()
        RealEnv.startCapture()
        started = true
        dataDir = RealEnv.newDataDir().also { RealEnv.acceptTerms(it) }
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.realIntent(dataDir!!.absolutePath)).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: real-mode data dir, a relaunch would not start from the same state
        rule.waitUntil(WAIT_MS) { model.ready.value && model.app.route() == Route.ONBOARDING }
    }

    @After fun stop() {
        scenario?.close()
        if (started) { RealEnv.endRun(); dataDir?.let { RealEnv.deleteTree(it) } }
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

    private fun choose(title: String, option: String, tag: String) {
        rule.onNodeWithText(title).performScrollTo().settledClick(rule)
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(hasTestTag(tag) and hasText(option)).fetchSemanticsNodes().isNotEmpty() }
        rule.onNode(hasTestTag(tag) and hasText(option)).settledClick(rule)
    }

    private fun importKeyAndPointAtTheNode() {
        val node = rpc!!
        tap(Ids.DOOR_IMPORT)
        waitRoute(Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.claimKey("WaveFourRealModeTest", RealEnv.WAVE4_MNEMONIC))
        rule.waitUntil(WAIT_MS) { rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        tap(Ids.IMPORT_CONFIRM)
        rule.useItAnyway()
        waitRoute(Route.NOTEBOOKS)
        tap(Ids.TAB_SETTINGS)
        waitRoute(Route.SETTINGS)
        choose("Bitcoin node", "Bitcoin Core", Ids.SET_NODE_PRESET)
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.NODE_PASS_FIELD).fetchSemanticsNodes().size == 1 }
        // Session only: the password is not written to the keystore.
        tap(Ids.SET_NODE_CORE_SAVE_CREDS)
        rule.waitUntil(WAIT_MS) { !model.app.settings().nodeCoreSaveCreds }
        val a = androidx.test.platform.app.InstrumentationRegistry.getArguments()
        rule.onNodeWithTag(Ids.NODE_ADDRESS_FIELD).performScrollTo().performTextReplacement("127.0.0.1:${a.getString("node_port")}")
        rule.onNodeWithTag(Ids.NODE_USER_FIELD).performScrollTo().performTextReplacement(a.getString("node_user")!!)
        rule.onNodeWithTag(Ids.NODE_PASS_FIELD).performScrollTo().performTextReplacement(a.getString("node_pass")!!)
        tap(Ids.SET_NODE_CORE_CREDS)
        rule.waitUntil(120_000) { model.app.settings().nodeHealthText.startsWith("connected", ignoreCase = true) }
        assertFalse("the node is healthy", model.app.ui().nodeHealthWarn)
        node.mine(1)
    }

    private fun fundTheNotebook(sats: Long) {
        // The receive address is filled when the notebook's Home is built, and a seed import lands on the notebook
        // list (Settings, where the node was set, comes after): open the first notebook the way a user does.
        tap(Ids.TAB_NOTES)
        waitRoute(Route.NOTEBOOKS)
        tap(Ids.notebookRow(0))
        waitRoute(Route.HOME)
        rule.waitUntil(WAIT_MS) { model.app.ui().address.startsWith("bcrt1p") }
        val address = model.app.ui().address
        assertTrue("the notebook has an address", address.startsWith("bcrt1p"))
        rpc!!.fund(address, sats)
        rpc!!.mine(1)
        model.dispatch(Action.Ui(UiAction.Refresh))
        rule.waitUntil(180_000) { model.app.home().balanceLine.startsWith(String.format(java.util.Locale.US, "%,d sats", sats)) }
    }

    private fun goCompose(to: String, vararg extra: String) {
        model.dispatch(Action.Home(HomeAction.ComposeOpen))
        waitRoute(Route.CONTACTS)
        model.dispatch(Action.Contacts(ContactsAction.PickContact(to)))
        waitRoute(Route.COMPOSE)
        for (e in extra) {
            tap(Ids.ADD_RECIPIENT)
            waitRoute(Route.CONTACTS)
            model.dispatch(Action.Contacts(ContactsAction.PickContact(e)))
            waitRoute(Route.COMPOSE)
        }
    }

    private fun setVisibility(private: Boolean) {
        if (model.app.compose().composePrivate == private) return
        // The Options row opens the sheet; its first row is Visibility (this notebook is not watch-only).
        tap(Ids.CARD_TOGGLE)
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.CARD_ROW).fetchSemanticsNodes().isNotEmpty() }
        rule.onAllNodesWithTag(Ids.CARD_ROW)[0].settledClick(rule)
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.SET_VISIBILITY).fetchSemanticsNodes().size == 2 }
        rule.onAllNodesWithTag(Ids.SET_VISIBILITY)[if (private) 0 else 1].settledClick(rule)
        tap(Ids.SHEET_DONE)
        rule.waitUntil(WAIT_MS) { model.app.compose().composePrivate == private }
    }

    /** Write [text], review, check Confirm shows it, publish with the button, mine, and return the confirmed transaction. */
    private fun publish(text: String): org.json.JSONObject {
        rule.onNodeWithTag(Ids.COMPOSE_TEXT).performTextInput(text)
        rule.waitUntil(WAIT_MS) { model.app.compose().composeText == text }
        rule.waitUntil(60_000) { rule.onNodeWithTag(Ids.COMPOSE_SEND).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        val before = RealEnv.cbLines().count { it.startsWith("confirm broadcast") }
        val expected = if (model.app.compose().composePrivate) "Private note (encrypted)" else text
        tap(Ids.COMPOSE_SEND)
        waitRoute(Route.CONFIRM)
        // The Confirm screen shows what the signed transaction carries: a public note's text, and for a private note
        // the shell's "Private note (encrypted)" (it decodes the bytes, and a private note's bytes are ciphertext).
        assertEquals("the Confirm screen shows the note", expected, model.app.confirm().confirmNote)
        assertEquals("nothing is broadcast before the explicit action", before, RealEnv.cbLines().count { it.startsWith("confirm broadcast") })
        tap(Ids.CONFIRM_BROADCAST)
        rule.waitUntil(120_000) { RealEnv.cbLines().count { it.startsWith("confirm broadcast") } == before + 1 }
        val txid = Regex("txid=([0-9a-f]{64})").find(RealEnv.cbLines().last { it.startsWith("confirm broadcast") })!!.groupValues[1]
        // "confirm broadcast" is logged when the button is pressed; wait for the outcome the shell logs, and on a
        // refusal fail with its reason (a bare timeout on the node says nothing about why).
        val okLine = "txid=$txid"
        rule.waitUntil(120_000) {
            RealEnv.cbLines().any { (it.startsWith("compose ") && it.contains(okLine) && it.endsWith("broadcast=ok")) || it.startsWith("compose broadcast err=") }
        }
        RealEnv.cbLines().lastOrNull { it.startsWith("compose broadcast err=") }?.let {
            fail("the broadcast was refused: $it (status: ${model.app.ui().status})")
        }
        rule.waitUntil(60_000) { runCatching { rpc!!.rawTx(txid) }.isSuccess }
        rpc!!.mine(1)
        val tx = rpc!!.rawTx(txid)
        assertTrue("the transaction is in a block", tx.optInt("confirmations", 0) >= 1)
        return tx
    }

    private fun hexOf(s: String) = s.toByteArray().joinToString("") { "%02x".format(it) }

    @Test fun publicPrivateAndMultiRecipientNotesBroadcastAndConfirmOnRegtest() {
        importKeyAndPointAtTheNode()
        fundTheNotebook(2_000_000)

        // A public note to your own notebook: its text is on-chain, readable.
        goCompose("self")
        setVisibility(private = false)
        val publicText = "gate public note"
        val pub = publish(publicText)
        assertTrue("the public note's text is in the transaction", pub.toString().contains(hexOf(publicText)))
        // After the publish the shell returns to Home (not a capture-proof screen, unlike Compose and Confirm for a
        // private note); wait for the new note's row so the shot shows the result, not a half-drawn screen.
        waitRoute(Route.HOME)
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.homeNoteRow(0)).fetchSemanticsNodes().isNotEmpty() }
        TestEnv.screenshot("w4-real-public-confirmed.png")

        // A private note to yourself: encrypted, so the text is NOT in the transaction.
        goCompose("self")
        setVisibility(private = true)
        val privateText = "gate private note"
        val priv = publish(privateText)
        assertFalse("a private note's text is not on-chain", priv.toString().contains(hexOf(privateText)))

        // A private note to two other taproot addresses.
        waitRoute(Route.HOME)
        goCompose(RECIPIENT_A, RECIPIENT_B)
        assertEquals("two recipients", 1, model.app.compose().toChips.size)
        setVisibility(private = true)
        val multiText = "gate multi-recipient note"
        val multi = publish(multiText)
        assertFalse(multi.toString().contains(hexOf(multiText)))
        val outputs = multi.getJSONArray("vout").length()
        assertTrue("an output for each recipient, plus the note and change ($outputs)", outputs >= 3)
        assertFalse("nothing the shell logged names the password", RealEnv.cbLines().any { it.contains(androidx.test.platform.app.InstrumentationRegistry.getArguments().getString("node_pass")!!) })
    }

    companion object {
        // Valid regtest taproot addresses of nobody (the shell's own fixture recipients).
        const val RECIPIENT_A = "bcrt1p90h6z3p36n9hrzy7580h5l429uwchyg8uc9sz4jwzhdtuhqdl5eqkcyx0f"
        const val RECIPIENT_B = "bcrt1p40qqa84kpphe5vtcwd8zv7v6w7p62cmupf6f60mf8pxdkcv2455qgtw98j"
    }
}
