package com.byteapps.graffito

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.isSecureRoute
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ExportPsbtAction
import uniffi.graffito_shell.FundingWalletScreenAction
import uniffi.graffito_shell.FundingWalletsAction
import uniffi.graffito_shell.ImportSignedPsbtAction
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.ViewInput

/**
 * Wave 5B screens (external wallets, add a wallet, sign on another device, bring the signed copy back) through the
 * stateless [GraffitoContent] on the shell's fixture views, with a recording dispatch: what is shown, what each control
 * sends, and what the empty, invalid and refused states say. Every click is a [settledClick].
 */
class WaveFiveBScreensTest {
    @get:Rule val rule = createComposeRule()
    private val apps = mutableListOf<GraffitoApp>()
    private val sent = mutableListOf<Action>()
    private val inputs = mutableListOf<ViewInput>()
    private var views by mutableStateOf<ScreenViews?>(null)

    @After fun close() { apps.forEach { it.close() } }

    private fun fixture(name: String): ScreenViews {
        val a = GraffitoApp.newFixture(name).also { apps += it }
        return ScreenViews.of(a)
    }

    private fun show(v: ScreenViews) {
        views = v
        rule.setContent { GraffitoTheme { GraffitoContent(views!!, sent::add, { inputs.add(it); 0L }) } }
    }

    private fun tap(tag: String) {
        val n = rule.onNodeWithTag(tag)
        try { n.performScrollTo() } catch (e: AssertionError) { }
        n.settledClick(rule)
    }
    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size
    private fun onText(t: String) = rule.onAllNodesWithText(t).fetchSemanticsNodes().size

    private val firstLabel = "Signer · bc1p5cyxnux…"

    // ---- external wallets (list) ----------------------------------------------------------------

    @Test fun theListShowsEachWalletWithItsBalanceAndAddsOne() {
        show(fixture("funding-wallets"))
        for (id in listOf("aa", "bb", "cc")) rule.onNodeWithTag(Ids.fundingWalletRow(id)).assertIsDisplayed()
        rule.onNodeWithText(firstLabel).assertIsDisplayed()
        rule.onNodeWithText("Taproot · 220,000 sats · 2 coins").assertIsDisplayed()
        rule.onNodeWithText("Segwit · 45,000 sats · 1 coin").assertIsDisplayed()
        // A wallet that was never scanned says so in plain words, not "tap to scan".
        rule.onNodeWithText("Segwit · not checked yet").assertIsDisplayed()
        assertEquals("the active one says what it is doing", 1, onText("Paying the note you are writing"))
        assertTrue("no watch-only jargon", rule.onAllNodesWithText("watch", substring = true, ignoreCase = true).fetchSemanticsNodes().isEmpty())
        rule.onNodeWithText("Add external wallet").assertIsDisplayed()
        tap(Ids.FUNDING_ADD)
        assertEquals(listOf<Action>(Action.FundingWallets(FundingWalletsAction.AddFundingWallet)), sent)
    }

    @Test fun aRowOpensThatWalletForTheNote() {
        show(fixture("funding-wallets"))
        tap(Ids.fundingWalletRow("bb"))
        assertEquals(listOf<Action>(Action.FundingWallets(FundingWalletsAction.UseFundingWallet("bb"))), sent)
    }

    @Test fun theRowMenuRefreshesAndRenames() {
        show(fixture("funding-wallets"))
        rule.onNodeWithContentDescription("Options for $firstLabel").settledClick(rule)
        tap(Ids.FUNDING_REFRESH_WALLET)
        rule.onNodeWithContentDescription("Options for $firstLabel").settledClick(rule)
        tap(Ids.FUNDING_RENAME)
        assertEquals(
            listOf<Action>(
                Action.FundingWallets(FundingWalletsAction.RefreshFundingWallet("aa")),
                Action.FundingWallets(FundingWalletsAction.FundRenameStart("aa", firstLabel)),
            ),
            sent,
        )
    }

    @Test fun removingAsksFirstAndCancelSendsNothing() {
        show(fixture("funding-wallets"))
        rule.onNodeWithContentDescription("Options for $firstLabel").settledClick(rule)
        rule.onNodeWithText("Remove").settledClick(rule)
        rule.onNodeWithText("Remove $firstLabel?").assertIsDisplayed()
        rule.onNodeWithText("Cancel").settledClick(rule)
        assertTrue("nothing was sent", sent.isEmpty())
        assertEquals("the dialog closed", 0, onText("Remove $firstLabel?"))
        rule.onNodeWithContentDescription("Options for $firstLabel").settledClick(rule)
        rule.onNodeWithText("Remove").settledClick(rule)
        tap(Ids.FUNDING_REMOVE)
        assertEquals(listOf<Action>(Action.FundingWallets(FundingWalletsAction.RemoveFundingWallet("aa"))), sent)
    }

    @Test fun anEmptyListExplainsAndStillOffersToAdd() {
        show(fixture("funding-wallets-empty"))
        rule.onNodeWithText("No external wallets yet").assertIsDisplayed()
        rule.onNodeWithText("Add one with an account key (xpub) or a descriptor exported from your other wallet.").assertIsDisplayed()
        assertEquals("no rows", 0, count(Ids.fundingWalletRow("aa")))
        rule.onNodeWithTag(Ids.FUNDING_ADD).assertIsEnabled()
    }

    // ---- add a wallet ----------------------------------------------------------------------------

    @Test fun aValidEntryShowsWhatItIsAndSaves() {
        show(fixture("funding-wallet"))
        rule.onNodeWithTag(Ids.FUNDING_DESCRIPTOR_FIELD).assertIsDisplayed()
        rule.onNodeWithText("Taproot wallet · fingerprint a1b2c3d4").assertIsDisplayed()
        rule.onNodeWithText("First address, to compare with your other wallet").assertIsDisplayed()
        rule.onNodeWithTag(Ids.FUNDING_SAVE).assertIsEnabled()
        tap(Ids.FUNDING_SAVE)
        assertEquals(listOf<Action>(Action.FundingWalletScreen(FundingWalletScreenAction.FundingUse)), sent)
    }

    @Test fun openingAFileAsksTheShellForOne() {
        show(fixture("funding-wallet"))
        tap(Ids.FUNDING_FILE)
        assertEquals(listOf<Action>(Action.FundingWalletScreen(FundingWalletScreenAction.FundingFile)), sent)
    }

    @Test fun aBlankFormSaysWhatToDoAndSavingWaitsForTheShellsVerdict() {
        show(fixture("funding-wallet-blank"))
        rule.onNodeWithTag(Ids.FUNDING_SAVE).assertIsNotEnabled()
        rule.onNodeWithText("Paste or open a wallet export to continue.").assertIsDisplayed()
        // Typing sends the text and asks the shell to check it; the shell's answer (still invalid here) decides.
        rule.onNodeWithTag(Ids.FUNDING_DESCRIPTOR_FIELD).performTextInput("tr(x")
        assertEquals(listOf<ViewInput>(ViewInput.FundingDescriptor("tr(x")), inputs.filterIsInstance<ViewInput.FundingDescriptor>())
        assertTrue(sent.contains(Action.FundingWalletScreen(FundingWalletScreenAction.FundingChanged("tr(x"))))
        rule.onNodeWithTag(Ids.FUNDING_SAVE).assertIsNotEnabled()
        rule.onNodeWithText("This entry is not a wallet yet: fix it above to continue.").assertIsDisplayed()
    }

    @Test fun aRefusedEntryShowsTheShellsReasonAndCannotBeSaved() {
        show(fixture("funding-wallet-invalid"))
        rule.onNodeWithText("not a valid descriptor, xpub or wallet export").assertIsDisplayed()
        rule.onNodeWithTag(Ids.FUNDING_SAVE).assertIsNotEnabled()
        assertEquals("no first-address card for a refused entry", 0, onText("First address, to compare with your other wallet"))
    }

    // ---- sign on another device ------------------------------------------------------------------

    @Test fun theUnsignedPsbtIsShownAsAQrWithCopyShareAndSave() {
        show(fixture("export-psbt"))
        rule.onNodeWithContentDescription("QR code of the unsigned transaction").assertIsDisplayed()
        rule.onNodeWithText("Network fee").assertIsDisplayed()
        rule.onNodeWithText("360 sats").assertIsDisplayed()
        rule.onNodeWithText("1 input · 180 vB").assertIsDisplayed()
        tap(Ids.PSBT_COPY)
        tap(Ids.PSBT_SAVE)
        tap(Ids.PSBT_GOTO_IMPORT)
        assertEquals(
            listOf<Action>(
                Action.Ui(UiAction.PsbtCopy),
                Action.ExportPsbt(ExportPsbtAction.PSBT_SAVE),
                Action.ExportPsbt(ExportPsbtAction.PSBT_GOTO_IMPORT),
            ),
            sent,
        )
        rule.onNodeWithText("I have the signed copy").assertIsDisplayed()
    }

    @Test fun theTransactionTextOpensOnRequest() {
        val v = fixture("export-psbt")
        show(v)
        assertEquals("closed at first", 0, count(Ids.PSBT_BASE64))
        rule.onNodeWithText("Transaction text").performScrollTo().settledClick(rule)
        rule.onNodeWithTag(Ids.PSBT_BASE64).assertIsDisplayed()
        assertTrue(v.exportPsbt.psbtBase64.startsWith("cHNidP8"))
    }

    @Test fun aLongPsbtSaysItIsTooLargeForOneQrAndOffersTheOtherWays() {
        show(fixture("export-psbt-multiframe"))
        assertEquals("no QR of a first frame alone", 0, rule.onAllNodesWithContentDescription("QR code of the unsigned transaction").fetchSemanticsNodes().size)
        rule.onNodeWithText("Too large for one QR code (frame 1 / 6)").assertIsDisplayed()
        rule.onNodeWithTag(Ids.PSBT_COPY).assertIsEnabled()
        rule.onNodeWithTag(Ids.PSBT_SAVE).assertIsEnabled()
    }

    // ---- bring the signed copy back --------------------------------------------------------------

    @Test fun theSignedCopyIsCheckedOnlyOnceThereIsSomething() {
        show(fixture("import-signed-psbt"))
        rule.onNodeWithTag(Ids.PSBT_LOADED).assertIsNotEnabled()
        rule.onNodeWithText("Paste the signed copy or open its file to continue.").assertIsDisplayed()
        rule.onNodeWithTag(Ids.PSBT_IMPORT_FIELD).performTextInput("  cHNidP8BAAA=  ")
        rule.onNodeWithTag(Ids.PSBT_LOADED).assertIsEnabled()
        tap(Ids.PSBT_LOADED)
        // The shell gets the text without the spaces around it.
        assertEquals(listOf<Action>(Action.Ui(UiAction.PsbtLoaded("cHNidP8BAAA="))), sent)
    }

    @Test fun openingAFileAndGoingBackAreTheShellsActions() {
        show(fixture("import-signed-psbt"))
        tap(Ids.PSBT_IMPORT_FILE)
        rule.onNodeWithText("Back to the unsigned copy").settledClick(rule)
        assertEquals(
            listOf<Action>(Action.ImportSignedPsbt(ImportSignedPsbtAction.PSBT_IMPORT_FILE), Action.Ui(UiAction.NavBack)),
            sent,
        )
    }

    @Test fun aRefusedSignedCopyShowsTheShellsReasonNextToTheButton() {
        show(fixture("import-signed-psbt-error"))
        rule.onNodeWithTag(Ids.STATUS).assertIsDisplayed()
        rule.onNodeWithText("import: this PSBT is not signed, or was not made by this app").assertIsDisplayed()
    }

    // ---- capture-proof ---------------------------------------------------------------------------

    @Test fun theTwoPsbtScreensAreCaptureProof() {
        assertTrue(isSecureRoute(Route.EXPORT_PSBT, notePrivate = false))
        assertTrue(isSecureRoute(Route.IMPORT_SIGNED_PSBT, notePrivate = false))
    }
}
