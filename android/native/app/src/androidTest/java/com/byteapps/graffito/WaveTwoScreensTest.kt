package com.byteapps.graffito

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.filterToOne
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ActivityAction
import uniffi.graffito_shell.HomeAction
import uniffi.graffito_shell.ModalsAction
import uniffi.graffito_shell.NoteAction
import uniffi.graffito_shell.NotebooksAction
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.ViewInput

/**
 * The five Wave 2 screens (notebooks, home, note, activity, public keys) and
 * the modals they open, in the real activity on their bridge fixtures: each
 * renders its fixture, its controls exist by tag, each action dispatches the
 * expected `Action` (`dispatched()` is compared whole), text fields send the
 * expected `ViewInput`, and back sends `NavBack`. The pending-note variants
 * (overflow menu, Speed up) are in [WaveTwoPendingNoteTest].
 */
class WaveTwoScreensTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel

    @After fun tearDown() { scenario?.close() }

    private fun launch(fixture: String, route: Route? = null) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s ->
            s.onActivity { model = it.model }
        }
        rule.waitUntil(10_000) { model.ready.value }
        if (route != null) rule.onNodeWithTag(Ids.screen(route)).assertIsDisplayed()
        model.app.clearDispatched()
        model.app.clearInputs()
    }

    private fun waitDispatched(want: List<Action>) {
        try { rule.waitUntil(5_000) { model.app.dispatched() == want } } catch (e: Throwable) { /* assert below says what differs */ }
        assertEquals(want, model.app.dispatched())
        model.app.clearDispatched()
    }

    private fun waitInputs(want: List<ViewInput>) {
        try { rule.waitUntil(5_000) { model.app.inputs() == want } } catch (e: Throwable) { }
        assertEquals(want, model.app.inputs())
        model.app.clearInputs()
    }

    private fun tap(tag: String) {
        val n = rule.onNodeWithTag(tag)
        try { n.performScrollTo() } catch (e: AssertionError) { /* a fixed part of the screen */ }
        n.performClick()
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size

    private fun textOf(tag: String): String = rule.onNodeWithTag(tag, useUnmergedTree = true).fetchSemanticsNode().config
        .getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""

    private fun backSendsNavBack() {
        rule.onNodeWithTag(Ids.NAV_BACK).performClick()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
        TestEnv.systemBack()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    // ---- notebooks -----------------------------------------------------------------------------

    @Test fun notebooksListRowsActionsAndArchive() {
        launch("notebooks", Route.NOTEBOOKS)
        assertEquals("the notebook list is a root: no back control", 0, count(Ids.NAV_BACK))
        val names = listOf("Daily notes", "Receipts", "Travel log")
        for ((i, n) in names.withIndex()) {
            assertEquals(n, textOf(Ids.notebookRowName(i)))
            assertEquals(1, count(Ids.notebookRow(i)))
            assertTrue(textOf(Ids.notebookRowBalance(i)).contains("sats"))
        }
        assertEquals("the archived notebook stays hidden until asked", 0, onText("Old experiments"))
        tap(Ids.notebookRow(1))
        // Rename and Archive are in each row's overflow menu.
        rule.onAllNodesWithContentDescription("Notebook options")[0].performClick()
        tap(Ids.NB_RENAME_START)
        rule.onAllNodesWithContentDescription("Notebook options")[2].performClick()
        tap(Ids.NB_ARCHIVE)
        tap(Ids.CREATE_NOTEBOOK)
        tap(Ids.REFRESH_NOTEBOOKS)
        tap(Ids.OPEN_ACTIVITY)
        waitDispatched(listOf(
            Action.Notebooks(NotebooksAction.OpenNotebook(1)),
            Action.Notebooks(NotebooksAction.NbRenameStart(0, "Daily notes")),
            Action.Notebooks(NotebooksAction.NbArchive(2, true)),
            Action.Notebooks(NotebooksAction.CreateNotebook),
            Action.Ui(UiAction.RefreshNotebooks),
            Action.Ui(UiAction.OpenActivity),
        ))
        // The archived section: expanding it is a UI-written view field; Restore and the row dispatch.
        rule.onNodeWithText("Archived (1)").performScrollTo().performClick()
        waitInputs(listOf(ViewInput.ShowArchived(true)))
        rule.onNodeWithText("Old experiments").assertIsDisplayed().performClick()
        tap(Ids.NB_ARCHIVE)
        waitDispatched(listOf(
            Action.Notebooks(NotebooksAction.OpenNotebook(3)),
            Action.Notebooks(NotebooksAction.NbArchive(3, false)),
        ))
    }

    private fun onText(t: String) = rule.onAllNodesWithText(t).fetchSemanticsNodes().size

    @Test fun nbRenameDialogSendsInputSavesAndCancels() {
        launch("modal-nb-rename", Route.NOTEBOOKS)
        rule.waitUntil(5_000) { count(Ids.MODAL_NB_RENAME) == 1 }
        rule.onNodeWithTag(Ids.MODAL_NB_RENAME_FIELD).assertIsDisplayed()
        rule.onNodeWithTag(Ids.MODAL_NB_RENAME_FIELD).performTextReplacement("Receipts 2")
        waitInputs(listOf(ViewInput.NbRenameInput("Receipts 2")))
        tap(Ids.NB_RENAME_SAVE)
        waitDispatched(listOf(Action.Modals(ModalsAction.NbRenameSave("Receipts 2"))))
        tap(Ids.NB_RENAME_CANCEL)
        waitDispatched(listOf(Action.Ui(UiAction.NbRenameCancel)))
        // The first back may only close the keyboard the field opened.
        val want = listOf<Action>(Action.Ui(UiAction.NavBack))
        TestEnv.systemBack()
        try { rule.waitUntil(2_500) { model.app.dispatched() == want } } catch (e: Throwable) { TestEnv.systemBack() }
        waitDispatched(want)
    }

    // ---- home ----------------------------------------------------------------------------------

    @Test fun homeBalanceNotesFiltersAndActions() {
        launch("home", Route.HOME)
        val v = model.views.value!!
        assertEquals("184,220 sats · block 214,562", textOf(Ids.HOME_BALANCE))
        assertEquals(v.home.notebookTitle, "Daily notes")
        rule.onNodeWithText("Daily notes").assertIsDisplayed()
        // Notes: text and status are separate nodes of the row.
        assertEquals(v.ui.notes[0].title, textOf(Ids.homeNoteText(0)))
        assertEquals("pending", textOf(Ids.homeNoteStatus(0)))
        assertEquals("confirmed", textOf(Ids.homeNoteStatus(2)))
        // One "From" chip opens the "Show notes from" sheet; choosing a sender excludes the others.
        rule.onNodeWithText("From").assertIsDisplayed().performClick()
        rule.onNodeWithText("Show notes from").assertIsDisplayed()
        rule.onNodeWithText("Search senders").assertIsDisplayed()
        rule.onNodeWithText("All senders").assertIsDisplayed()
        rule.onNodeWithText("Contact A").performClick()
        waitInputs(listOf(ViewInput.FilterExpanded(true), ViewInput.FilterExpanded(false)))
        // The banner after publishing: the newest note is own and pending.
        rule.onNodeWithText("Note published. It's pending until confirmed.").assertIsDisplayed()
        rule.onAllNodesWithTag(Ids.OPEN_NOTE)[0].performClick()
        tap(Ids.COMPOSE_OPEN)
        tap(Ids.OPEN_ACTIVITY)
        tap(Ids.REFRESH)
        waitDispatched(listOf(
            Action.Home(HomeAction.ToggleSender(v.ui.senders[0].key, true)),
            Action.Home(HomeAction.ToggleSender(v.ui.senders[2].key, true)),
            Action.Home(HomeAction.OpenNote(v.ui.notes[0].id)),
            Action.Home(HomeAction.ComposeOpen),
            Action.Ui(UiAction.OpenActivity),
            Action.Ui(UiAction.Refresh),
        ))
        backSendsNavBack()
    }

    @Test fun homeReceiveSheetShowsAddressCopyAndCloses() {
        launch("home", Route.HOME)
        val address = model.views.value!!.ui.address
        assertEquals("the sheet is closed until Receive is tapped", 0, count(Ids.MODAL_QR_ZOOM))
        tap(Ids.HOME_ADDRESS)
        rule.waitUntil(5_000) { count(Ids.MODAL_QR_ZOOM) == 1 }
        rule.onNodeWithText("Each note costs a small network fee. Send bitcoin to this address and your balance updates automatically.").assertIsDisplayed()
        rule.onNodeWithContentDescription("QR code of your receive address").assertIsDisplayed()
        rule.onNodeWithText("Share").assertIsDisplayed()
        tap(Ids.COPY_TEXT)
        waitDispatched(listOf(Action.Ui(UiAction.CopyText("address", RedactedSecret(address)))))
        TestEnv.systemBack()
        rule.waitUntil(5_000) { count(Ids.MODAL_QR_ZOOM) == 0 }
    }

    @Test fun qrZoomModalShowsTheAddressQrAndClosesWithBack() {
        launch("modal-qr-zoom", Route.HOME)
        rule.waitUntil(5_000) { count(Ids.MODAL_QR_ZOOM) == 1 }
        rule.onNodeWithText("Close").performClick()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    // ---- note ----------------------------------------------------------------------------------

    @Test fun confirmedNoteHeaderBodyStatusAndMenu() {
        launch("note", Route.NOTE)
        val v = model.views.value!!
        val body = "Bring the spare hardware wallet on Thursday, and the cable that fits it."
        assertEquals(body, textOf(Ids.NOTE_DETAIL))
        assertTrue(textOf(Ids.NOTE_STATUS).startsWith("Confirmed"))
        rule.onNodeWithText("Private").assertIsDisplayed()
        rule.onNodeWithText("To Daily notes").assertIsDisplayed()
        assertEquals("no Speed up once confirmed", 0, count(Ids.ACT_BUMP_OPEN))
        tap(Ids.NOTE_TXID)
        tap(Ids.NOTE_REPLY)
        // Overflow: Copy text, Share (and Reply all, web viewer) but no Rebroadcast on a confirmed note.
        rule.onNodeWithContentDescription("More options").performClick()
        rule.onNodeWithText("Copy text").assertIsDisplayed()
        rule.onNodeWithText("Share").assertIsDisplayed()
        assertEquals("Send again is only offered while pending", 0, onText("Send again"))
        rule.onNodeWithTag(Ids.COPY_TEXT).performClick()
        rule.onNodeWithContentDescription("More options").performClick()
        rule.onNodeWithTag(Ids.NOTE_OPEN_WEB).performClick()
        val want = mutableListOf<Action>(
            Action.Ui(UiAction.CopyText("txid", RedactedSecret(v.note.noteTxid))),
            Action.Note(NoteAction.REPLY_TO_NOTE),
            Action.Ui(UiAction.CopyText("note-text", RedactedSecret(body))),
            Action.Note(NoteAction.OPEN_NOTE_WEB),
        )
        waitDispatched(want)
        backSendsNavBack()
    }

    // ---- activity ------------------------------------------------------------------------------

    @Test fun activityRowsStatusAndRowActions() {
        launch("activity", Route.ACTIVITY)
        val v = model.views.value!!
        rule.onNodeWithText(v.activity.activitySummary).assertIsDisplayed()
        assertEquals("pending", textOf(Ids.activityRowStatus(0)))
        assertEquals("confirmed", textOf(Ids.activityRowStatus(3)))
        // Row 0: pending and bumpable: Speed up, Rebroadcast, explorer and copy are all offered.
        val r0 = v.ui.activity[0]
        rule.onAllNodesWithContentDescription("Transaction options")[0].performClick()
        tap(Ids.ACT_BUMP_OPEN)
        rule.onAllNodesWithContentDescription("Transaction options")[0].performClick()
        tap(Ids.ACT_RETRY)
        rule.onAllNodesWithContentDescription("Transaction options")[0].performClick()
        tap(Ids.COPY_VALUE)
        val expl = v.ui.activity.indexOfFirst { it.explorer.isNotEmpty() }
        val want = mutableListOf<Action>(
            Action.Activity(ActivityAction.ActBumpOpen(r0.refId, r0.isNote)),
            Action.Ui(UiAction.ActRetry(r0.refId, r0.isNote)),
            Action.Ui(UiAction.CopyValue(r0.txid)),
        )
        if (expl >= 0) {
            rule.onAllNodesWithContentDescription("Transaction options")[expl].performClick()
            tap(Ids.ACT_EXPLORER)
            want += Action.Ui(UiAction.ActExplorer(v.ui.activity[expl].explorer))
        }
        tap(Ids.REFRESH_NOTEBOOKS)
        want += Action.Ui(UiAction.RefreshNotebooks)
        waitDispatched(want)
        // A confirmed row offers no Speed up or Rebroadcast.
        val confirmed = v.ui.activity.indexOfFirst { !it.pending }
        rule.onAllNodesWithContentDescription("Transaction options")[confirmed].performClick()
        assertEquals(0, count(Ids.ACT_BUMP_OPEN))
        assertEquals(0, count(Ids.ACT_RETRY))
        TestEnv.systemBack()
        rule.waitForIdle()
        model.app.clearDispatched()
        backSendsNavBack()
    }

    @Test fun bumpDialogSendsRateConfirmsAndCancels() {
        launch("modal-bump-dialog", Route.ACTIVITY)
        rule.waitUntil(5_000) { count(Ids.MODAL_BUMP) == 1 }
        rule.onNodeWithText("Speed up note").assertIsDisplayed()
        rule.onNodeWithText("Current fee: 396 sats (2.0 sat/vB)").assertIsDisplayed()
        rule.onNodeWithText("New fee: 594 sats").assertIsDisplayed()
        rule.onNodeWithTag(Ids.MODAL_BUMP_RATE).performTextReplacement("4")
        waitInputs(listOf(ViewInput.BumpRate("4")))
        waitDispatched(listOf(Action.Modals(ModalsAction.ActBumpRateChanged("4"))))
        tap(Ids.ACT_BUMP_CONFIRM)
        waitDispatched(listOf(Action.Modals(ModalsAction.ActBumpConfirm)))
        rule.onAllNodesWithTag(Ids.NAV_BACK).filterToOne(hasText("Cancel")).performClick()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    // ---- public keys ---------------------------------------------------------------------------

    @Test fun publicKeysExpandCopyAndBack() {
        launch("public-keys", Route.PUBLIC_KEYS)
        val rows = model.views.value!!.publicKeys.revealPublicRows
        rule.onNodeWithText("Account xpub").assertIsDisplayed()
        rule.onNodeWithText("Descriptor (tr)").assertIsDisplayed()
        // The first row starts expanded: its value, QR and Copy show; the second is collapsed.
        assertEquals(rows[0].value, textOf(Ids.PUBLIC_KEY_VALUE))
        rule.onNodeWithContentDescription("QR code of Account xpub").assertIsDisplayed()
        assertEquals(1, count(Ids.PUBLIC_KEY_VALUE))
        tap(Ids.COPY_VALUE)
        rule.onNodeWithText("Descriptor (tr)").performScrollTo().performClick()
        rule.waitUntil(5_000) { count(Ids.PUBLIC_KEY_VALUE) == 2 }
        rule.onAllNodesWithTag(Ids.COPY_VALUE)[1].performScrollTo().performClick()
        waitDispatched(listOf(
            Action.Ui(UiAction.CopyValue(rows[0].value)),
            Action.Ui(UiAction.CopyValue(rows[1].value)),
        ))
        backSendsNavBack()
    }

    // ---- the wallet tab reaches Transactions -------------------------------------------------

    @Test fun coinsPlaceholderOffersTransactions() {
        launch("coins", Route.COINS)
        tap(Ids.OPEN_ACTIVITY)
        waitDispatched(listOf(Action.Ui(UiAction.OpenActivity)))
    }
}
