package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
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
 * The Wave 5B gate on the REAL shell and a REAL regtest node: a public note is paid for by an external wallet, whose
 * keys stay in the node's own throwaway wallet (the "other device"). The app builds the unsigned PSBT and shows it on
 * the Export screen, the test signs it with `walletprocesspsbt` in that wallet, the signed PSBT is pasted into the
 * Import screen, reviewed on Confirm, published with the explicit button, and a mined block confirms it.
 *
 * Nothing in the app signs here: the signature comes from the regtest wallet. The throwaway wallet is swept back to the
 * node's wallet and unloaded at the end, pass or fail. A run without a node skips, and `require_node=1` (CI,
 * native-verify) turns that skip into a failure.
 */
class WaveFiveBRealModeTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private var dataDir: java.io.File? = null
    private var rpc: RegtestRpc? = null
    private var started = false
    private var wallet: String? = null

    @Before fun start() {
        rpc = RegtestRpc.fromArguments()
        if (androidx.test.platform.app.InstrumentationRegistry.getArguments().getString("require_node") == "1") {
            assertNotNull("require_node=1 but no node_port/node_user/node_pass arguments: the external-wallet gate cannot run", rpc)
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
        wallet?.let { rpc?.sweepBackAndUnload(it) }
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
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.claimKey("WaveFiveBRealModeTest", RealEnv.WAVE5B_MNEMONIC))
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

    private fun setVisibility(private: Boolean) {
        if (model.app.compose().composePrivate == private) return
        tap(Ids.CARD_TOGGLE)
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.CARD_ROW).fetchSemanticsNodes().isNotEmpty() }
        rule.onAllNodesWithTag(Ids.CARD_ROW)[0].settledClick(rule)
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.SET_VISIBILITY).fetchSemanticsNodes().size == 2 }
        rule.onAllNodesWithTag(Ids.SET_VISIBILITY)[if (private) 0 else 1].settledClick(rule)
        tap(Ids.SHEET_DONE)
        rule.waitUntil(WAIT_MS) { model.app.compose().composePrivate == private }
    }

    /** The shell's own words for why a step did not happen, for a failure message. */
    private fun why(): String =
        "status: ${model.app.ui().status}; cb: " + RealEnv.cbLines().filter { it.contains("err") || it.contains("fail") }.takeLast(3)

    @Test fun anExternalWalletPaysAPublicNoteThroughASignedPsbt() {
        val node = rpc!!
        importKeyAndPointAtTheNode()

        // The notebook's own Home (its address exists once Home is built), then a public note to yourself.
        tap(Ids.TAB_NOTES)
        waitRoute(Route.NOTEBOOKS)
        tap(Ids.notebookRow(0))
        waitRoute(Route.HOME)
        rule.waitUntil(WAIT_MS) { model.app.ui().address.startsWith("bcrt1p") }

        // The "other device": a wallet of the node that holds its own keys, with a coin.
        val name = "w5b-${System.nanoTime()}"
        node.createWallet(name)
        wallet = name
        val descriptor = node.receiveDescriptor(name).replace("/0/*", "/<0;1>/*")
        assertTrue("a taproot descriptor with key origins to import: $descriptor", descriptor.startsWith("tr([") && descriptor.contains("/<0;1>/*"))
        val funded = 500_000L
        node.fund(node.newAddress(name), funded)
        node.mine(1)
        assertEquals("the wallet holds the coin", funded, node.balanceSats(name))

        model.dispatch(Action.Home(HomeAction.ComposeOpen))
        waitRoute(Route.CONTACTS)
        model.dispatch(Action.Contacts(ContactsAction.PickContact("self")))
        waitRoute(Route.COMPOSE)

        // Choose a funding wallet: the list is empty, adding one imports its descriptor (typed as a user would paste it).
        model.dispatch(Action.Ui(UiAction.OpenFunding))
        waitRoute(Route.FUNDING_WALLETS)
        assertEquals("no wallet saved yet", 0, model.views.value!!.ui.fundingWallets.size)
        tap(Ids.FUNDING_ADD)
        waitRoute(Route.FUNDING_WALLET)
        assertEquals("the save button waits for a valid entry", false, model.views.value!!.fundingWalletScreen.fundingValid)
        rule.onNodeWithTag(Ids.FUNDING_DESCRIPTOR_FIELD).performTextInput(descriptor)
        rule.waitUntil(WAIT_MS) { model.views.value!!.fundingWalletScreen.fundingValid }
        tap(Ids.FUNDING_SAVE)
        // Saving scans the wallet in the background ("scanning funding wallet…" shows at once, Save is disabled) and
        // returns to Compose with external funding armed; a refusal stays on the screen with its reason.
        rule.waitUntil(WAIT_MS) { model.views.value!!.fundingWalletScreen.fundingBusy || model.views.value?.ui?.screen == Route.COMPOSE }
        rule.waitUntil(180_000) {
            val v = model.views.value
            v?.ui?.screen == Route.COMPOSE || (v != null && !v.fundingWalletScreen.fundingBusy && v.ui.status.isNotEmpty())
        }
        if (model.views.value?.ui?.screen != Route.COMPOSE) fail("the wallet was not accepted. ${why()}")
        waitRoute(Route.COMPOSE)
        assertTrue("paying from the external wallet", model.views.value!!.ui.fundExternal)
        assertTrue("the wallet is ready to pay: ${model.views.value!!.ui.payFromBalance}", model.views.value!!.ui.fundingReady)
        assertTrue("its balance is the coin: ${model.views.value!!.ui.payFromBalance}", model.views.value!!.ui.payFromBalance.contains("500,000 sats"))

        // A public note (leaving Compose reset the choice), then sign on another device.
        setVisibility(private = false)
        val text = "external wallet gate note"
        rule.onNodeWithTag(Ids.COMPOSE_TEXT).performTextInput(text)
        rule.waitUntil(WAIT_MS) { model.app.compose().composeText == text }
        rule.waitUntil(60_000) { rule.onNodeWithTag(Ids.FUND_BUILD).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        val confirmBefore = RealEnv.cbLines().count { it.startsWith("confirm broadcast") }
        tap(Ids.FUND_BUILD)
        waitRoute(Route.EXPORT_PSBT)

        // The Export screen's view carries the unsigned PSBT: sign it in the external wallet, as its own device would.
        val unsigned = model.views.value!!.exportPsbt.psbtBase64
        assertTrue("the unsigned PSBT is base64 of a PSBT: ${unsigned.take(12)}", unsigned.startsWith("cHNidP8"))
        assertEquals("nothing is broadcast before the review", confirmBefore, RealEnv.cbLines().count { it.startsWith("confirm broadcast") })
        val signed = node.signPsbt(name, unsigned)
        assertTrue("the signer changed the PSBT", signed != unsigned)

        // Bring the signed copy back: paste it, check it, review it.
        tap(Ids.PSBT_GOTO_IMPORT)
        waitRoute(Route.IMPORT_SIGNED_PSBT)
        rule.onNodeWithTag(Ids.PSBT_IMPORT_FIELD).performTextInput(signed)
        tap(Ids.PSBT_LOADED)
        rule.waitUntil(WAIT_MS) { model.views.value?.ui?.screen == Route.CONFIRM || model.views.value?.ui?.status?.startsWith("import") == true }
        if (model.views.value?.ui?.screen != Route.CONFIRM) fail("the signed PSBT was refused. ${why()}")
        waitRoute(Route.CONFIRM)
        assertEquals("the Review screen shows the note the signed transaction carries", text, model.app.confirm().confirmNote)
        val txid = model.app.confirm().confirmTxid
        assertTrue("the transaction id is shown: $txid", Regex("[0-9a-f]{64}").matches(txid))
        assertEquals("nothing is broadcast before the explicit action", confirmBefore, RealEnv.cbLines().count { it.startsWith("confirm broadcast") })

        tap(Ids.CONFIRM_BROADCAST)
        rule.waitUntil(120_000) { RealEnv.cbLines().count { it.startsWith("confirm broadcast") } == confirmBefore + 1 }
        // "confirm broadcast" is logged at the press; the outcome is `compose id=<txid> … broadcast=ok` (the note is
        // recorded) or a failed status. On a refusal fail with the shell's reason, not a bare timeout.
        rule.waitUntil(120_000) {
            RealEnv.cbLines().any { (it.startsWith("compose id=$txid") && it.endsWith("broadcast=ok")) || it.startsWith("fund-broadcast txid=$txid") } ||
                model.app.ui().status.startsWith("Could not publish")
        }
        if (model.app.ui().status.startsWith("Could not publish")) fail("the broadcast was refused: ${model.app.ui().status}")
        rule.waitUntil(60_000) { runCatching { node.rawTx(txid) }.isSuccess }
        node.mine(1)
        val tx = node.rawTx(txid)
        assertTrue("the transaction is in a block", tx.optInt("confirmations", 0) >= 1)
        assertTrue("the public note's text is in the transaction", tx.toString().contains(text.toByteArray().joinToString("") { "%02x".format(it) }))
        assertTrue("the external wallet paid: its balance is lower than before", node.balanceSats(name) < funded)
        waitRoute(Route.HOME)
        assertFalse("nothing the shell logged names the password", RealEnv.cbLines().any { it.contains(androidx.test.platform.app.InstrumentationRegistry.getArguments().getString("node_pass")!!) })
    }
}
