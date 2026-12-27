package com.byteapps.graffito

import android.view.WindowManager
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.filterToOne
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.SECURE_ROUTES
import com.byteapps.graffito.ui.isSecureRoute
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ModalsAction
import uniffi.graffito_shell.PrivateKeysAction
import uniffi.graffito_shell.QuantumKeysAction
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.ViewInput

/**
 * Wave 6 (keys): Private keys and Quantum keys in the real activity on their bridge fixtures. Both routes are
 * capture-proof; Private keys shows nothing secret until the shell has a picked, available format; Copy hands the
 * shell's own secret back (`CopySecret`), never a value the screen made; every control dispatches the expected
 * `Action` (`dispatched()` compared whole); the secret fields send the expected `ViewInput`; the replace dialog is
 * its own secure window. Expected secret values are read from the fixture, never typed here; the fixtures hold the
 * existing reveal phrase or obviously fake placeholders.
 */
class WaveSixScreensTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel

    @After fun tearDown() { scenario?.close() }

    private fun launch(fixture: String, route: Route? = null) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture, blockScreenshots = true)).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: waits on model.ready, not a tag
        rule.waitUntil(10_000) { model.ready.value }
        if (route != null) rule.onNodeWithTag(Ids.screen(route)).assertIsDisplayed()
        model.app.clearDispatched()
        model.app.clearInputs()
    }

    private fun fixtureApp(name: String): GraffitoApp = GraffitoApp.newFixture(name)

    private fun waitDispatched(want: List<Action>) {
        try { rule.waitUntil(WAIT_MS) { model.app.dispatched() == want } } catch (e: Throwable) { /* assert below says what differs */ }
        assertEquals(want, model.app.dispatched())
        model.app.clearDispatched()
    }

    private fun waitInputs(want: List<ViewInput>) {
        try { rule.waitUntil(WAIT_MS) { model.app.inputs() == want } } catch (e: Throwable) { }
        assertEquals(want, model.app.inputs())
        model.app.clearInputs()
    }

    private fun tap(tag: String) {
        val n = rule.onNodeWithTag(tag)
        try { n.performScrollTo() } catch (e: AssertionError) { /* a fixed part of the screen */ }
        n.settledClick(rule)
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag, useUnmergedTree = true).fetchSemanticsNodes().size

    private fun textCount(t: String) = rule.onAllNodesWithText(t, substring = true, useUnmergedTree = true).fetchSemanticsNodes().size

    private fun textOf(tag: String): String = rule.onNodeWithTag(tag, useUnmergedTree = true).fetchSemanticsNode().config
        .getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""

    private fun secure(): Boolean {
        var on = false
        scenario!!.onActivity { on = it.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0 }
        return on
    }

    /** FLAG_SECURE of the window the node with [tag] lives in (a dialog is a window of its own). */
    private fun windowSecure(tag: String): Boolean {
        val root = rule.onNodeWithTag(tag).fetchSemanticsNode().root as android.view.View
        val lp = root.rootView.layoutParams as WindowManager.LayoutParams
        return lp.flags and WindowManager.LayoutParams.FLAG_SECURE != 0
    }

    private fun backSendsNavBack() {
        rule.onNodeWithTag(Ids.NAV_BACK).settledClick(rule)
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    // ---- capture-proof ------------------------------------------------------------------------

    @Test fun bothKeyRoutesAreSecureRoutes() {
        assertTrue(Route.PRIVATE_KEYS in SECURE_ROUTES)
        assertTrue(Route.QUANTUM_KEYS in SECURE_ROUTES)
        assertTrue(isSecureRoute(Route.PRIVATE_KEYS, notePrivate = false))
        assertTrue(isSecureRoute(Route.QUANTUM_KEYS, notePrivate = false))
        // Negative control: the public keys screen is not capture-proof, so the check can say no.
        assertFalse(isSecureRoute(Route.PUBLIC_KEYS, notePrivate = false))
    }

    @Test fun theRealWindowIsSecureOnBothKeyScreens() {
        launch("settings", Route.SETTINGS)
        rule.waitUntil(5_000) { !secure() }
        assertFalse("settings itself is not secure (the check can say no)", secure())
        model.loadFixture("private-keys-hidden")
        rule.waitUntil(5_000) { count(Ids.screen(Route.PRIVATE_KEYS)) == 1 }
        rule.waitUntil(5_000) { secure() }
        assertTrue("private keys sets FLAG_SECURE", secure())
        model.loadFixture("quantum-keys-no-key")
        rule.waitUntil(5_000) { count(Ids.screen(Route.QUANTUM_KEYS)) == 1 }
        rule.waitForIdle()
        assertTrue("quantum keys sets FLAG_SECURE", secure())
    }

    // ---- private keys ------------------------------------------------------------------------

    @Test fun privateKeysShowNothingSecretBeforeAFormatIsPicked() {
        launch("private-keys-hidden", Route.PRIVATE_KEYS)
        assertTrue("the shell's own state: no format picked yet", model.views.value!!.ui.revealPrivateFormat.isEmpty())
        assertEquals("no value, word grid or QR on screen", 0, count(Ids.PRIVATE_KEY_VALUE))
        assertEquals(0, count(Ids.PRIVATE_KEY_QR))
        assertEquals(0, count(Ids.PRIVATE_KEY_SEEDQR_TOGGLE))
        // The reveal phrase is present in the base fixture's data on other screens; none of it is drawn here.
        val phrase = fixtureApp("private-keys-recovery").privateKeys().revealWordList.reveal()
        for (w in phrase) assertEquals("word not drawn", 0, rule.onAllNodesWithText(w, useUnmergedTree = true).fetchSemanticsNodes().size)
        assertEquals(0, textCount("FIXTURE-NOT-A-KEY"))
        rule.onNodeWithText("Tap a format to reveal it", substring = true).assertIsDisplayed()
        rule.onNodeWithTag(Ids.PRIVATE_KEY_COPY).assertIsNotEnabled()
        rule.onNodeWithText("Choose a format to show it first.").assertIsDisplayed()
        // A disabled Copy sends nothing.
        rule.onNodeWithTag(Ids.PRIVATE_KEY_COPY).settledClick(rule)
        rule.waitForIdle()
        assertEquals(emptyList<Action>(), model.app.dispatched())
        // One chip per available format, each dispatching the shell's PrivateSelect with its own name.
        for (f in listOf("recovery", "xprv", "hex", "wif")) tap(Ids.privateKeyFormat(f))
        waitDispatched(listOf("recovery", "xprv", "hex", "wif").map { Action.PrivateKeys(PrivateKeysAction.PrivateSelect(it)) })
        backSendsNavBack()
    }

    @Test fun aPickedFormatTheShellDidNotMarkAvailableIsNotDrawn() {
        // The plain fixture: format "recovery" with words in the view, but reveal_has_recovery false (the shell's
        // own state never looks like this; the screen's guard holds anyway).
        launch("private-keys", Route.PRIVATE_KEYS)
        val v = model.views.value!!
        assertEquals("recovery", v.ui.revealPrivateFormat)
        assertFalse(v.privateKeys.revealHasRecovery)
        assertTrue(v.privateKeys.revealWordList.size > 0)
        assertEquals(0, count(Ids.PRIVATE_KEY_VALUE))
        assertEquals(0, count(Ids.privateKeyFormat("recovery")))
        rule.onNodeWithTag(Ids.PRIVATE_KEY_COPY).assertIsNotEnabled()
    }

    @Test fun recoveryPhraseShowsTheWordsTogglesSeedQrAndHasNoCopy() {
        launch("private-keys-recovery", Route.PRIVATE_KEYS)
        val want = fixtureApp("private-keys-recovery").privateKeys()
        assertEquals(want.revealWordList.reveal().joinToString(" "), textOf(Ids.PRIVATE_KEY_VALUE))
        assertEquals("no notebook picker for the recovery phrase", 0, count(Ids.privateKeyNotebookRow(0)))
        assertEquals(0, count(Ids.PRIVATE_KEY_QR))
        assertEquals("no Copy for the words", 0, count(Ids.PRIVATE_KEY_COPY))
        assertEquals(0, textCount("Choose a format to show it first."))
        // SeedQR is a UI-written field of the shell: the toggle sends it, and the model shows the QR in the words' place.
        tap(Ids.PRIVATE_KEY_SEEDQR_TOGGLE)
        waitInputs(listOf(ViewInput.RevealShowSeedqr(true)))
        rule.waitUntil(WAIT_MS) { count(Ids.PRIVATE_KEY_QR) == 1 }
        assertEquals(0, count(Ids.PRIVATE_KEY_VALUE))
        rule.onNodeWithText("Show words").assertIsDisplayed()
        assertEquals("no Copy for the SeedQR", 0, count(Ids.PRIVATE_KEY_COPY))
        assertEquals(emptyList<Action>(), model.app.dispatched())
        // The control: another format has it.
        model.loadFixture("private-keys-wif")
        rule.waitUntil(WAIT_MS) { count(Ids.PRIVATE_KEY_COPY) == 1 }
        rule.onNodeWithTag(Ids.PRIVATE_KEY_COPY).assertIsEnabled()
    }

    @Test fun notebookKeyShowsValueQrAndThePickerAndCopiesTheShellsSecret() {
        launch("private-keys-wif", Route.PRIVATE_KEYS)
        val want = fixtureApp("private-keys-wif").privateKeys()
        assertEquals(want.revealPrivateValue.reveal(), textOf(Ids.PRIVATE_KEY_VALUE))
        assertEquals(1, count(Ids.PRIVATE_KEY_QR))
        assertEquals(3, want.revealNbRows.size)
        for (i in 0 until 3) assertEquals(1, count(Ids.privateKeyNotebookRow(i)))
        tap(Ids.privateKeyNotebookRow(2))
        tap(Ids.privateKeyNotebookRow(0))
        tap(Ids.PRIVATE_KEY_COPY)
        waitDispatched(listOf(
            Action.PrivateKeys(PrivateKeysAction.PrivatePickNotebook(2)),
            Action.PrivateKeys(PrivateKeysAction.PrivatePickNotebook(0)),
            Action.PrivateKeys(PrivateKeysAction.CopySecret(want.revealPrivateValue)),
        ))
        backSendsNavBack()
    }

    // ---- quantum keys ------------------------------------------------------------------------

    @Test fun quantumKeysCopyPublicLevelsGenerateAndImport() {
        launch("quantum-keys-no-key", Route.QUANTUM_KEYS)
        val want = fixtureApp("quantum-keys-no-key").quantumKeys()
        assertEquals(want.pqKeyFingerprint, textOf(Ids.PQ_FINGERPRINT))
        tap(Ids.PQ_COPY_PUBLIC)
        waitDispatched(listOf(Action.QuantumKeys(QuantumKeysAction.PqCopyPublic)))
        assertEquals("Advanced starts closed", 0, count(Ids.PQ_GENERATE))
        assertEquals("no separate key in this fixture", 0, count(Ids.PQ_MY_KEY))
        tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_GENERATE) == 1 }
        assertEquals(0, count(Ids.PQ_MY_KEY))
        for (l in listOf("512", "1024", "768")) tap(Ids.pqLevel(l))
        waitDispatched(listOf("512", "1024", "768").map { Action.QuantumKeys(QuantumKeysAction.PqSetLevel(it)) })
        // The two secret fields write the shell's secret view fields.
        rule.onNodeWithTag(Ids.PQ_EXTRA_FIELD).performScrollTo().performTextReplacement("dice 3 5 1")
        waitInputs(listOf(ViewInput.PqGenExtra(RedactedSecret("dice 3 5 1"))))
        rule.onNodeWithTag(Ids.PQ_IMPORT_SUBMIT).performScrollTo().assertIsNotEnabled()
        rule.onNodeWithTag(Ids.PQ_IMPORT_FIELD).performScrollTo().performTextReplacement("not a key")
        waitInputs(listOf(ViewInput.PqImportText(RedactedSecret("not a key"))))
        tap(Ids.PQ_IMPORT_PASTE)
        tap(Ids.PQ_IMPORT_FILE)
        tap(Ids.PQ_IMPORT_SUBMIT)
        waitDispatched(listOf(
            Action.QuantumKeys(QuantumKeysAction.PqImportPaste),
            Action.QuantumKeys(QuantumKeysAction.PqImportFile),
            Action.QuantumKeys(QuantumKeysAction.PqImportSubmit),
        ))
        // Generate shares Import's guard (both write the keychain); it comes back when the guard's backstop passes.
        rule.waitUntil(WAIT_MS) { rule.onNodeWithTag(Ids.PQ_GENERATE).fetchSemanticsNode().config.getOrNull(SemanticsProperties.Disabled) == null }
        tap(Ids.PQ_GENERATE)
        // Until the shell answers, a second tap cannot generate twice: the button is off.
        rule.onNodeWithTag(Ids.PQ_GENERATE).assertIsNotEnabled()
        waitDispatched(listOf(Action.QuantumKeys(QuantumKeysAction.PqGenerate)))
        backSendsNavBack()
    }

    @Test fun quantumKeysUsesTheGuidesWords() {
        launch("quantum-keys-no-key", Route.QUANTUM_KEYS)
        rule.waitUntil(WAIT_MS) { textCount("A quantum receive key for this notebook") == 1 }
        // What the words promise is true for a key without a recovery phrase too: it comes back with the key; and which key seals a self-note.
        assertEquals(1, textCount("with quantum protection — it comes back whenever you restore your key."))
        assertEquals(1, textCount("Derived from your key — it comes back whenever you restore that key; backup is optional."))
        tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_GENERATE) == 1 }
        assertEquals(1, textCount("does NOT come from your recovery phrase"))
        assertEquals(1, textCount("use THIS key, never your notebook's quantum key."))
        assertEquals(1, textCount("Extra randomness (optional)"))
        for (old in listOf("post-quantum", "seed", "entropy")) {
            val n = rule.onAllNodesWithText(old, substring = true, ignoreCase = true, useUnmergedTree = true).fetchSemanticsNodes().size
            assertEquals("\"$old\" is not on the screen", 0, n)
        }
    }

    @Test fun aSeparateQuantumKeyShowsItsFingerprintAndCopiesItsPublicHalf() {
        launch("quantum-keys-has-key", Route.QUANTUM_KEYS)
        val ui = fixtureApp("quantum-keys-has-key").ui()
        tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_MY_KEY) == 1 }
        assertEquals(ui.pqImportFp, textOf(Ids.PQ_MY_KEY))
        rule.onNodeWithText(ui.pqImportSource).assertExists()
        tap(Ids.PQ_IMPORTED_COPY_PUBLIC)
        waitDispatched(listOf(Action.QuantumKeys(QuantumKeysAction.PqImportedCopyPublic)))
    }

    @Test fun theReplaceDialogIsASecureWindowAndSendsTheShellsActions() {
        launch("modal-pq-replace-confirm", Route.QUANTUM_KEYS)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_REPLACE) == 1 }
        assertTrue("the dialog window carries FLAG_SECURE", windowSecure(Ids.MODAL_PQ_REPLACE))
        assertTrue("the screen under it is secure too", secure())
        rule.onNodeWithText("Replace your quantum key?").assertIsDisplayed()
        rule.onNodeWithTag(Ids.PQ_REPLACE_CANCEL).settledClick(rule)
        // Fixture mode records actions and leaves the dialog up, so Replace is still there to tap.
        rule.onNodeWithTag(Ids.PQ_REPLACE_CONFIRM).settledClick(rule)
        waitDispatched(listOf(
            Action.Modals(ModalsAction.PqReplaceCancel),
            Action.Ui(UiAction.PqReplaceConfirm),
        ))
    }

    // ---- quantum key backups: derived backup, "my quantum key" export and remove -------------

    @Test fun theDerivedKeyOffersItsOptionalBackup() {
        launch("quantum-keys-no-key", Route.QUANTUM_KEYS)
        rule.onNodeWithText("Optional — this key comes back whenever you restore your key.", substring = true).assertExists()
        tap(Ids.PQ_OPEN_BACKUP)
        waitDispatched(listOf(Action.Ui(UiAction.OpenPqBackupConfirm)))
    }

    @Test fun theBackupDialogIsASecureWindowAndCopiesThroughTheShell() {
        launch("modal-pq-backup-confirm", Route.QUANTUM_KEYS)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_BACKUP) == 1 }
        assertTrue("the dialog window carries FLAG_SECURE", windowSecure(Ids.MODAL_PQ_BACKUP))
        rule.onNodeWithText("Back up your quantum private key?").assertIsDisplayed()
        // A phone offers Copy only (the Slint app's Save… is desktop-only).
        assertEquals(0, textCount("Save"))
        rule.onNodeWithTag(Ids.PQ_BACKUP_COPY).settledClick(rule)
        // The screen's back chevron shares the tag: pick the dialog's Cancel.
        rule.onAllNodesWithTag(Ids.NAV_BACK).filterToOne(hasText("Cancel")).settledClick(rule)
        waitDispatched(listOf(Action.Modals(ModalsAction.PqCopyPrivate), Action.Ui(UiAction.NavBack)))
    }

    @Test fun aSeparateQuantumKeyOffersExportAndRemovesOnlyAfterAConfirm() {
        launch("quantum-keys-has-key", Route.QUANTUM_KEYS)
        assertEquals("only a lost key opens Advanced by itself", 0, count(Ids.PQ_OPEN_EXPORT))
        tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_MY_KEY) == 1 }
        assertEquals(1, count(Ids.PQ_OPEN_EXPORT))
        tap(Ids.PQ_OPEN_EXPORT)
        waitDispatched(listOf(Action.Ui(UiAction.OpenPqExportPrivateConfirm)))
        rule.onNodeWithText("If you remove this key, notes sealed to it can't be read unless you have a backup of it.").assertExists()
        // Remove asks first; Cancel sends nothing.
        tap(Ids.PQ_REMOVE_KEY)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_DIALOG) == 1 }
        assertTrue("the confirm is a secure window over the secure screen", windowSecure(Ids.PQ_REMOVE_DIALOG))
        rule.onNodeWithText("Notes sealed to this key can't be read again unless you have a backup of it. This cannot be undone.").assertIsDisplayed()
        rule.onNodeWithText("Remove key").assertIsDisplayed()
        rule.waitForIdle()
        assertEquals("opening the confirm removes nothing", emptyList<Action>(), model.app.dispatched())
        rule.onNodeWithTag(Ids.PQ_REMOVE_CANCEL).settledClick(rule)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_DIALOG) == 0 }
        rule.waitForIdle()
        assertEquals("Cancel removes nothing", emptyList<Action>(), model.app.dispatched())
        tap(Ids.PQ_REMOVE_KEY)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_DIALOG) == 1 }
        rule.onNodeWithTag(Ids.PQ_REMOVE_CONFIRM).settledClick(rule)
        waitDispatched(listOf(Action.QuantumKeys(QuantumKeysAction.PqImportRemove)))
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_DIALOG) == 0 }
    }

    /** The lines after a tap are not named fixtures: `WaveFourScreensTest.theQuantumLineHasTheErrorColourExceptForANotice`. */
    @Test fun aLostKeyIsSaidByItsCardAndNotInTheBar() {
        launch("quantum-keys-lost", Route.QUANTUM_KEYS)
        val app = fixtureApp("quantum-keys-lost")
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_MY_KEY) == 1 }
        assertEquals(app.ui().pqImportFp, textOf(Ids.PQ_MY_KEY))
        assertEquals(1, textCount("Removing it lets you add a key again."))
        assertEquals(1, count(Ids.PQ_REMOVE_KEY))
        assertTrue("the shell has a line", app.quantumKeys().pqImportError.isNotEmpty())
        assertEquals("and the bar leaves it to the card", 0, count(Ids.PQ_ERROR))
    }

    @Test fun advancedOfALostKeyClosesAndOpens() {
        launch("quantum-keys-lost", Route.QUANTUM_KEYS)
        val warning = "Notes sealed to this key can't be read on this phone. Removing it lets you add a key again."
        // On the row itself, so a screen reader says it with "Advanced".
        fun signs() = rule.onAllNodes(hasTestTag(Ids.PQ_ADVANCED_TOGGLE) and hasText("Your saved quantum key can't be opened")).fetchSemanticsNodes().size
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_KEY) == 1 } // open on arrival
        rule.onNodeWithText(warning).performScrollTo().assertIsDisplayed()
        assertEquals("the card says it", 0, signs())
        tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitForIdle()
        assertEquals("closed", 0, count(Ids.PQ_REMOVE_KEY))
        assertEquals(0, textCount(warning))
        assertEquals("the closed row says it", 1, signs())
        tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitForIdle()
        assertEquals("open again", 1, count(Ids.PQ_REMOVE_KEY))
        rule.onNodeWithText(warning).performScrollTo().assertIsDisplayed()
        assertEquals(0, signs())
    }

    @Test fun aKeyThatOpensHasNoSignOnAdvanced() {
        launch("quantum-keys-has-key", Route.QUANTUM_KEYS)
        assertEquals("closed", 0, count(Ids.PQ_REMOVE_KEY))
        assertEquals(1, count(Ids.PQ_ADVANCED_TOGGLE))
        assertEquals(0, textCount("can't be opened"))
    }

    @Test fun noSeparateKeyMeansNoExportOrRemove() {
        launch("quantum-keys-no-key", Route.QUANTUM_KEYS)
        tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_GENERATE) == 1 }
        assertEquals(0, count(Ids.PQ_OPEN_EXPORT))
        assertEquals(0, count(Ids.PQ_REMOVE_KEY))
    }

    @Test fun theExportWarningShowsNothingSecretUntilReveal() {
        launch("modal-pq-export-private-confirm", Route.QUANTUM_KEYS)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_EXPORT) == 1 }
        rule.onNodeWithText("Export your quantum private key?").assertIsDisplayed()
        assertEquals("no QR before Reveal", 0, count(Ids.PQ_EXPORTED_QR))
        assertEquals(0, count(Ids.MODAL_PQ_EXPORTED))
        assertEquals(0, count(Ids.PQ_EXPORTED_COPY))
        rule.onNodeWithTag(Ids.PQ_EXPORT_REVEAL).settledClick(rule)
        // The screen's back chevron shares the tag: pick the dialog's Cancel.
        rule.onAllNodesWithTag(Ids.NAV_BACK).filterToOne(hasText("Cancel")).settledClick(rule)
        waitDispatched(listOf(Action.Modals(ModalsAction.PqImportedRevealPrivate), Action.Ui(UiAction.NavBack)))
    }

    @Test fun theRevealedExportIsASecureWindowWithQrAndCopyButNoArmorText() {
        launch("modal-pq-imported-private", Route.QUANTUM_KEYS)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_EXPORTED) == 1 }
        assertTrue("the revealed dialog carries FLAG_SECURE", windowSecure(Ids.MODAL_PQ_EXPORTED))
        assertTrue("the screen under it is secure too", secure())
        assertEquals(1, count(Ids.PQ_EXPORTED_QR))
        assertEquals("the armor is not drawn as text (QR and Copy only, as Slint)", 0, textCount("FIXTURE-NOT-A-KEY"))
        rule.onNodeWithTag(Ids.PQ_EXPORTED_COPY).settledClick(rule)
        rule.onNodeWithTag(Ids.PQ_EXPORTED_DONE).settledClick(rule)
        waitDispatched(listOf(Action.Modals(ModalsAction.PqImportedCopyPrivate), Action.Ui(UiAction.NavBack)))
    }

    @Test fun theReplaceDialogSaysWhatABackupIsFor() {
        launch("modal-pq-replace-confirm", Route.QUANTUM_KEYS)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_REPLACE) == 1 }
        rule.onNodeWithText("Notes sealed to your current key can't be read again unless you have a backup of it. This cannot be undone.").assertIsDisplayed()
        rule.onNodeWithText("Replace key").assertIsDisplayed()
    }
}
