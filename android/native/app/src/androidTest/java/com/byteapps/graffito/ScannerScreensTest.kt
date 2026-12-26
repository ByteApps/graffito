package com.byteapps.graffito

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import android.view.WindowManager
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.ScanStep
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ChangeAction
import uniffi.graffito_shell.ContactsAction
import uniffi.graffito_shell.FundingWalletScreenAction
import uniffi.graffito_shell.ImportKeyAction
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
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture, blockScreenshots = true)).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: waits on model.ready, not a tag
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
        Triple("scanner-import-key", Route.IMPORT_KEY, "Point your key or SeedQR at the camera"),
    )

    @Test fun eachScanOpensTheScannerWithItsHintAndCancelCloses() {
        for ((fx, route, hint) in scanners) {
            launch(fx, route)
            rule.waitUntil(10_000) { count(Ids.MODAL_SCANNING) == 1 }
            rule.onNodeWithText(hint).assertIsDisplayed()
            assertEquals(hint, model.app.modals().scanHint)
            assertTrue("the hint has its own id", count(Ids.SCAN_HINT) == 1)
            // Import signed PSBT and the key scan are capture-proof, so their shots would be black.
            if (route != Route.IMPORT_SIGNED_PSBT && route != Route.IMPORT_KEY) TestEnv.screenshot("scanner-$fx.png")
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

    // ---- the key scan ---------------------------------------------------------------------------

    // The public BIP-39 test vector (entropy 16 x 0x7f); not a real key.
    private val testWords = "legal winner thank year wave sausage worth useful legal winner thank yellow"

    private fun windowSecure(): Boolean {
        var on = false
        scenario!!.onActivity { on = it.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0 }
        return on
    }

    @Test fun theImportScreensScanButtonSendsImportScanAndNoNotice() {
        launch("import-key", Route.IMPORT_KEY)
        tap(Ids.IMPORT_SCAN)
        assertEquals(listOf<Action>(Action.ImportKey(ImportKeyAction.ImportScan)), model.app.dispatched())
        rule.waitForIdle()
        assertEquals("no 'not available' toast", 0, count(Ids.MODAL_TOAST_TEXT))
    }

    @Test fun theKeyScannerIsCaptureProofAndAPublicOneIsNot() {
        launch("scanner-import-key", Route.IMPORT_KEY)
        rule.waitUntil(10_000) { count(Ids.MODAL_SCANNING) == 1 }
        assertEquals(ScanPurpose.IMPORT_KEY, model.app.modals().scanPurpose)
        assertTrue("the shell marks the key scan secure", model.app.modals().scanSecure)
        rule.waitUntil(5_000) { windowSecure() }
        assertTrue("FLAG_SECURE while the key scanner is up", windowSecure())
        scenario?.close()
        // Control: a contact scan over the (public) contacts screen leaves the window capturable.
        launch("scanner-contact", Route.CONTACTS)
        rule.waitUntil(10_000) { count(Ids.MODAL_SCANNING) == 1 }
        assertFalse(model.app.modals().scanSecure)
        rule.waitForIdle()
        assertFalse("a public scan is not FLAG_SECURE", windowSecure())
    }

    @Test fun anInjectedMnemonicGoesToTheImportFieldAndClosesTheScanner() {
        launch("scanner-import-key", Route.IMPORT_KEY)
        rule.waitUntil(10_000) { count(Ids.MODAL_SCANNING) == 1 }
        assertEquals(ScanStep.Done, model.app.injectScan(testWords))
        rule.waitUntil(10_000) { count(Ids.MODAL_SCANNING) == 0 }
        // Asserted on the dispatch (the shell's ImportChanged), not on text read off the screen.
        assertEquals(listOf<Action>(Action.ImportKey(ImportKeyAction.ImportChanged(RedactedSecret(testWords)))), model.app.dispatched())
        rule.onNodeWithTag(Ids.screen(Route.IMPORT_KEY)).assertIsDisplayed()
    }

    @Test fun aKeyScanWithNothingInItIsRefusedWithANotice() {
        launch("scanner-import-key", Route.IMPORT_KEY)
        rule.waitUntil(10_000) { count(Ids.MODAL_SCANNING) == 1 }
        assertEquals(ScanStep.Done, model.app.injectScan("   "))
        rule.waitUntil(10_000) { count(Ids.MODAL_SCANNING) == 0 }
        assertTrue("nothing goes into the field", model.app.dispatched().isEmpty())
        assertTrue(model.app.importKey().importText.isEmpty())
        assertEquals("That QR code doesn't hold a key.", model.app.importKey().importNotice)
    }

    @Test fun withNoScanOpenInjectingDoesNothing() {
        launch("contacts", Route.CONTACTS)
        assertTrue(model.app.injectScan(address) is ScanStep.Failed)
        assertTrue(model.app.dispatched().isEmpty())
    }
}
