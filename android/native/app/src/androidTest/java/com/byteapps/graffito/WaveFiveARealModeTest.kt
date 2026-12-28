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
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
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
 * The Wave 5 (wallet) gate, unit A, on the REAL shell and a REAL regtest node: through the screens, a wallet that
 * holds several coins combines them into one (Wallet tab, Combine coins, destination, Review), a note published at the
 * lowest fee is sped up from the note and the replacement, not the original, is what confirms (RBF), and everything
 * the wallet holds is swept to an address outside the app, which receives the balance less the fee. The node is the
 * throwaway one `scripts/native-verify.sh` starts for the android step (credentials arrive as instrumentation
 * arguments and are never printed); with `require_node=1` a missing node is a failure, otherwise the run skips.
 * The key is the public test phrase; the run's key and keystore entry are wiped. One test method on purpose: the
 * three steps spend the same key's coins in turn.
 *
 * The shell's own result lines are what the test waits on, and it fails with their reason:
 * `wallet-consolidate txid=<id> coins=<n> …` or `wallet-consolidate broadcast err=…`,
 * `compose … txid=<id> … broadcast=ok` or `compose broadcast err=…`,
 * `act-bump ref=<id> txid=<id> fee=<n> rate=<r> ok` or `act-bump ref=<id> broadcast err=…`,
 * `sweep txid=<id> value=<n> fee=<n> …` or `sweep broadcast err=…`.
 */
class WaveFiveARealModeTest {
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
        // wallet gate would vanish from a run that still reads green.
        if (androidx.test.platform.app.InstrumentationRegistry.getArguments().getString("require_node") == "1") {
            org.junit.Assert.assertNotNull("require_node=1 but no node_port/node_user/node_pass arguments: the wallet gate cannot run", rpc)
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

    private fun shown(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().isNotEmpty()

    private fun choose(title: String, option: String, tag: String) {
        rule.onNodeWithText(title).performScrollTo().settledClick(rule)
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(hasTestTag(tag) and hasText(option)).fetchSemanticsNodes().isNotEmpty() }
        rule.onNode(hasTestTag(tag) and hasText(option)).settledClick(rule)
    }

    private fun importKeyAndPointAtTheNode() {
        val node = rpc!!
        tap(Ids.DOOR_IMPORT)
        waitRoute(Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.claimKey("WaveFiveARealModeTest", RealEnv.WAVE5A_MNEMONIC))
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

    /** Open the first notebook (the receive address is filled when its Home is built). */
    private fun openFirstNotebook(): String {
        tap(Ids.TAB_NOTES)
        waitRoute(Route.NOTEBOOKS)
        tap(Ids.notebookRow(0))
        waitRoute(Route.HOME)
        rule.waitUntil(WAIT_MS) { model.app.ui().address.startsWith("bcrt1p") }
        return model.app.ui().address
    }

    private fun fmt(sats: Long) = String.format(java.util.Locale.US, "%,d sats", sats)

    private fun cb(prefix: String) = RealEnv.cbLines().filter { it.startsWith(prefix) }

    /** Wait for the shell's outcome line of an operation and fail with its reason when it is the error line. */
    private fun awaitOutcome(since: Int, ok: (String) -> Boolean, errPrefix: String, what: String): String {
        rule.waitUntil(180_000) { RealEnv.cbLines().drop(since).any { ok(it) || it.startsWith(errPrefix) } }
        val line = RealEnv.cbLines().drop(since).first { ok(it) || it.startsWith(errPrefix) }
        if (line.startsWith(errPrefix) && !ok(line)) fail("$what was refused: $line (status: ${model.app.ui().status})")
        return line
    }

    private fun txidIn(line: String) = Regex("txid=([0-9a-f]{64})").find(line)!!.groupValues[1]

    @Test fun combineSpeedUpAndSweepOnRegtest() {
        val node = rpc!!
        importKeyAndPointAtTheNode()
        val address = openFirstNotebook()

        // ---- Combine coins: three funded outputs become one output back to the notebook ----------
        val funding = listOf(50_000L, 70_000L, 90_000L)
        for (f in funding) node.fund(address, f)
        node.mine(1)
        model.dispatch(Action.Ui(UiAction.Refresh))
        rule.waitUntil(180_000) { model.app.home().balanceLine.startsWith(fmt(funding.sum())) }

        tap(Ids.TAB_WALLET)
        waitRoute(Route.COINS)
        tap(Ids.REFRESH_COINS)
        rule.waitUntil(180_000) { model.views.value?.ui?.coins?.size == funding.size }
        assertEquals("the wallet lists every funded coin", funding.size, model.app.ui().coins.size)
        rule.waitUntil(WAIT_MS) { shown(Ids.CONSOLIDATE_WALLET_OPEN) && !model.app.ui().walletScanBusy }
        TestEnv.screenshot("w5-real-coins.png")
        tap(Ids.CONSOLIDATE_WALLET_OPEN)
        waitRoute(Route.ACCOUNT_PICKER)
        rule.waitUntil(WAIT_MS) { shown(Ids.accountRow(0)) }
        tap(Ids.accountRow(0))
        waitRoute(Route.CONFIRM)
        TestEnv.screenshot("w5-real-combine-review.png")
        assertEquals("nothing is broadcast before the explicit action", 0, cb("wallet-consolidate txid=").size)
        val combineSince = RealEnv.cbLines().size
        tap(Ids.CONFIRM_BROADCAST)
        val combineLine = awaitOutcome(combineSince, { it.startsWith("wallet-consolidate txid=") }, "wallet-consolidate broadcast err=", "the combine")
        val combineTx = txidIn(combineLine)
        assertTrue("it spent all three coins: $combineLine", combineLine.contains("coins=${funding.size}"))
        rule.waitUntil(60_000) { runCatching { node.rawTx(combineTx) }.isSuccess }
        node.mine(1)
        val combined = node.rawTx(combineTx)
        assertTrue("the combine is in a block", combined.optInt("confirmations", 0) >= 1)
        assertEquals("three coins in", funding.size, combined.getJSONArray("vin").length())
        assertEquals("one coin out", 1, combined.getJSONArray("vout").length())
        val out = combined.getJSONArray("vout").getJSONObject(0)
        assertEquals("back to the notebook", address, out.getJSONObject("scriptPubKey").optString("address"))
        val combinedSats = Math.round(out.getDouble("value") * 100_000_000.0)
        assertTrue("the fee came out of the total ($combinedSats)", combinedSats < funding.sum() && combinedSats > funding.sum() - 5_000)

        // ---- Speed up: a note at the lowest fee is replaced by a faster one ---------------------
        rule.waitUntil(WAIT_MS) { model.views.value?.ui?.screen == Route.NOTEBOOKS }
        openFirstNotebook()
        model.dispatch(Action.Ui(UiAction.Refresh))
        rule.waitUntil(180_000) { model.app.home().balanceLine.startsWith(fmt(combinedSats)) }
        model.dispatch(Action.Home(HomeAction.ComposeOpen))
        waitRoute(Route.CONTACTS)
        model.dispatch(Action.Contacts(ContactsAction.PickContact("self")))
        waitRoute(Route.COMPOSE)
        val text = "wave five speed-up"
        rule.onNodeWithTag(Ids.COMPOSE_TEXT).performTextInput(text)
        rule.waitUntil(WAIT_MS) { model.app.compose().composeText == text }
        rule.waitUntil(60_000) { rule.onNodeWithTag(Ids.COMPOSE_SEND).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        tap(Ids.COMPOSE_SEND)
        waitRoute(Route.CONFIRM)
        val confirmsBefore = cb("confirm broadcast").size
        val composeSince = RealEnv.cbLines().size
        tap(Ids.CONFIRM_BROADCAST)
        rule.waitUntil(120_000) { cb("confirm broadcast").size == confirmsBefore + 1 }
        val original = txidIn(cb("confirm broadcast").last())
        awaitOutcome(composeSince, { it.startsWith("compose ") && it.contains("txid=$original") && it.endsWith("broadcast=ok") }, "compose broadcast err=", "the note")
        rule.waitUntil(60_000) { runCatching { node.rawTx(original) }.isSuccess }
        val originalTx = node.rawTx(original)
        assertEquals("not mined yet", 0, originalTx.optInt("confirmations", 0))
        // The note is pending: open it and speed it up from there. The dialog offers the next rate.
        waitRoute(Route.HOME)
        rule.waitUntil(WAIT_MS) { shown(Ids.homeNoteRow(0)) }
        tap(Ids.homeNoteRow(0))
        waitRoute(Route.NOTE)
        // On a timeout say why: the shell's own verdict on this note (status, bumpable) and its last lines.
        try { rule.waitUntil(WAIT_MS) { shown(Ids.ACT_BUMP_OPEN) } } catch (e: Throwable) {
            val n = model.app.note()
            fail("Speed up never appeared: status=${n.noteStatus} bumpable=${n.noteBumpable} " +
                "(home row 0 opened; txid $original); last core lines: ${RealEnv.cbLines().takeLast(8)}")
        }
        tap(Ids.ACT_BUMP_OPEN)
        rule.waitUntil(WAIT_MS) { shown(Ids.MODAL_BUMP) }
        tap(Ids.ACT_BUMP_CONFIRM)
        waitRoute(Route.CONFIRM)
        val bumpSince = RealEnv.cbLines().size
        tap(Ids.CONFIRM_BROADCAST)
        val bumpLine = awaitOutcome(bumpSince, { it.startsWith("act-bump ref=") && it.endsWith(" ok") }, "act-bump ref=", "the speed-up")
        val replacement = Regex("txid=([0-9a-f]{64})").find(bumpLine)!!.groupValues[1]
        assertNotEquals("a replacement has its own id", original, replacement)
        rule.waitUntil(60_000) { runCatching { node.rawTx(replacement) }.isSuccess }
        assertTrue("the original is gone from the node (replaced)", runCatching { node.rawTx(original) }.isFailure)
        node.mine(1)
        val replaced = node.rawTx(replacement)
        assertTrue("the replacement is in a block", replaced.optInt("confirmations", 0) >= 1)
        assertEquals("it spends the same coin", originalTx.getJSONArray("vin").getJSONObject(0).getString("txid"), replaced.getJSONArray("vin").getJSONObject(0).getString("txid"))
        assertEquals("it pays the same outputs", originalTx.getJSONArray("vout").length(), replaced.getJSONArray("vout").length())
        assertTrue("the original never confirms", runCatching { node.rawTx(original) }.isFailure)

        // ---- Send all funds out: an address outside the app receives the balance less the fee ---
        // The speed-up returns to the note (no tab bar): go back to a tab root first.
        rule.waitUntil(WAIT_MS) { model.views.value?.ui?.screen != Route.CONFIRM }
        repeat(4) { if (!shown(Ids.TAB_WALLET)) { model.dispatch(Action.Ui(UiAction.NavBack)); rule.waitForIdle() } }
        tap(Ids.TAB_WALLET)
        waitRoute(Route.COINS)
        tap(Ids.REFRESH_COINS)
        rule.waitUntil(180_000) {
            val coins = model.views.value?.ui?.coins.orEmpty()
            coins.isNotEmpty() && coins.all { it.status == "confirmed" } && !model.app.ui().walletScanBusy
        }
        val destination = node.newAddress()
        tap(Ids.SWEEP_OPEN)
        waitRoute(Route.CONTACTS)
        rule.onNodeWithText("Bitcoin address").performScrollTo().performTextReplacement(destination)
        rule.waitUntil(WAIT_MS) { model.app.ui().contactInput == destination }
        tap(Ids.PICK_CONTACT)
        waitRoute(Route.SWEEP)
        rule.waitUntil(WAIT_MS) { model.app.sweep().sweepCoins.isNotEmpty() && !model.app.ui().walletScanBusy }
        val total = model.app.sweep().sweepCoins.sumOf { it.value.filter(Char::isDigit).toLong() }
        TestEnv.screenshot("w5-real-sweep.png")
        tap(Ids.SWEEP_SEND)
        waitRoute(Route.CONFIRM)
        val sweepSince = RealEnv.cbLines().size
        tap(Ids.CONFIRM_BROADCAST)
        val sweepLine = awaitOutcome(sweepSince, { it.startsWith("sweep txid=") }, "sweep broadcast err=", "the sweep")
        val sweepTx = txidIn(sweepLine)
        val fee = Regex("fee=(\\d+)").find(sweepLine)!!.groupValues[1].toLong()
        assertTrue("a plausible fee ($fee)", fee in 100..10_000)
        rule.waitUntil(60_000) { runCatching { node.rawTx(sweepTx) }.isSuccess }
        node.mine(1)
        assertTrue("the sweep is in a block", node.rawTx(sweepTx).optInt("confirmations", 0) >= 1)
        assertEquals("the outside address received the balance less the fee", total - fee, node.receivedSats(destination))
        assertFalse("nothing the shell logged names the password", RealEnv.cbLines().any { it.contains(androidx.test.platform.app.InstrumentationRegistry.getArguments().getString("node_pass")!!) })
    }
}
