package com.byteapps.graffito

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.ScanStep
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ChangeAction
import uniffi.graffito_shell.ContactsAction
import uniffi.graffito_shell.FundingWalletScreenAction
import uniffi.graffito_shell.ImportSignedPsbtAction
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.ScanPurpose
import uniffi.graffito_shell.UiAction

/**
 * The QR scanner in fixture mode on the real activity. The emulator has no usable camera, so the scan result is
 * injected (`injectScan`) and what the screen shows is what it shows without a camera: its hint and Cancel. The
 * decode itself is covered by the Rust tests that feed generated QR images to `push_frame`.
 *
 * UNVERIFIED by the author of this file: written without a Gradle or emulator run; the orchestrator runs it.
 */
class ScannerScreensTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel

    // A plain test address; not a real wallet.
    private val address = "tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx"

    @Before fun grantCamera() {
        // No permission dialog over the screens under test.
        TestEnv.shell("pm grant ${androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.packageName} android.permission.CAMERA")
    }

    @After fun tearDown() { scenario?.close() }

    private fun launch(fixture: String, route: Route) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s -> s.onActivity { model = it.model } }
        rule.waitUntil(10_000) { model.ready.value }
        rule.onNodeWithTag(Ids.screen(route)).assertIsDisplayed()
        model.app.clearDispatched()
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size

    private fun tap(tag: String) {
        val n = rule.onNodeWithTag(tag)
        try { n.performScrollTo() } catch (e: AssertionError) { }
        n.settledClick(rule)
    }

    // ---- the scan buttons ---------------------------------------------------------------------

    @Test fun eachScanButtonSendsItsScanAction() {
        launch("contacts", Route.CONTACTS)
        tap(Ids.CONTACT_SCAN)
        assertEquals(listOf<Action>(Action.Contacts(ContactsAction.ContactScan)), model.app.dispatched())

        model.app.loadFixture("change-custom")
        rule.waitUntil(10_000) { count(Ids.CHANGE_SCAN) == 1 }
        model.app.clearDispatched()
        tap(Ids.CHANGE_SCAN)
        assertEquals(listOf<Action>(Action.Change(ChangeAction.ChangeScan)), model.app.dispatched())

        model.app.loadFixture("funding-wallet-blank")
        rule.waitUntil(10_000) { count(Ids.FUNDING_SCAN) == 1 }
        model.app.clearDispatched()
        tap(Ids.FUNDING_SCAN)
        assertEquals(listOf<Action>(Action.FundingWalletScreen(FundingWalletScreenAction.FundingScan)), model.app.dispatched())

        model.app.loadFixture("import-signed-psbt")
        rule.waitUntil(10_000) { count(Ids.PSBT_IMPORT_SCAN) == 1 }
        model.app.clearDispatched()
        tap(Ids.PSBT_IMPORT_SCAN)
        assertEquals(listOf<Action>(Action.ImportSignedPsbt(ImportSignedPsbtAction.PSBT_IMPORT_SCAN)), model.app.dispatched())
    }

    // ---- the scanner screen -----------------------------------------------------------------------

    private val scanners = listOf(
        Triple("scanner-contact", Route.CONTACTS, "Point the recipient's address QR at the camera"),
        Triple("scanner-change", Route.CHANGE, "Point the change address QR at the camera"),
        Triple("scanner-funding", Route.FUNDING_WALLET, "Point the external wallet's QR at the camera"),
        Triple("scanner-psbt-progress", Route.IMPORT_SIGNED_PSBT, "Point the signed-transaction QR at the camera"),
    )

    @Test fun eachScanOpensTheScannerWithItsHintAndCancelCloses() {
        for ((fx, route, hint) in scanners) {
            launch(fx, route)
            rule.waitUntil(10_000) { count(Ids.MODAL_SCANNING) == 1 }
            rule.onNodeWithText(hint).assertIsDisplayed()
            assertEquals(hint, model.app.modals().scanHint)
            assertTrue("the hint has its own id", count(Ids.SCAN_HINT) == 1)
            // Import signed PSBT is a capture-proof screen, so its shot would be black.
            if (route != Route.IMPORT_SIGNED_PSBT) TestEnv.screenshot("scanner-$fx.png")
            tap(Ids.CANCEL_SCAN)
            assertEquals(listOf<Action>(Action.Ui(UiAction.CancelScan)), model.app.dispatched())
            scenario?.close()
        }
    }

    @Test fun systemBackSendsTheShellsNavBack() {
        launch("scanner-contact", Route.CONTACTS)
        rule.waitUntil(10_000) { count(Ids.MODAL_SCANNING) == 1 }
        scenario!!.onActivity { it.onBackPressedDispatcher.onBackPressed() }
        rule.waitUntil(10_000) { model.app.dispatched().isNotEmpty() }
        assertEquals(listOf<Action>(Action.Ui(UiAction.NavBack)), model.app.dispatched())
    }

    @Test fun anInjectedAddressRoutesToTheContactPickerAndClosesTheScanner() {
        launch("scanner-contact", Route.CONTACTS)
        rule.waitUntil(10_000) { count(Ids.MODAL_SCANNING) == 1 }
        assertEquals(ScanPurpose.CONTACT, model.app.modals().scanPurpose)
        assertEquals(ScanStep.Done, model.app.injectScan(address))
        rule.waitUntil(10_000) { count(Ids.MODAL_SCANNING) == 0 }
        assertEquals(listOf<Action>(Action.Contacts(ContactsAction.PickContact(address))), model.app.dispatched())
    }

    @Test fun anInjectedSignedCopyLoadsAndClosesTheScanner() {
        launch("scanner-psbt-progress", Route.IMPORT_SIGNED_PSBT)
        rule.waitUntil(10_000) { count(Ids.MODAL_SCANNING) == 1 }
        assertEquals(ScanStep.Done, model.app.injectScan("cHNidP8BAAA="))
        rule.waitUntil(10_000) { count(Ids.MODAL_SCANNING) == 0 }
        assertEquals(listOf<Action>(Action.Ui(UiAction.PsbtLoaded("cHNidP8BAAA="))), model.app.dispatched())
    }

    @Test fun withNoScanOpenInjectingDoesNothing() {
        launch("contacts", Route.CONTACTS)
        assertTrue(model.app.injectScan(address) is ScanStep.Failed)
        assertTrue(model.app.dispatched().isEmpty())
    }
}
