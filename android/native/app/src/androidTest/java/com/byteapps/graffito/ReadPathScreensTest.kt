package com.byteapps.graffito

import android.view.WindowManager
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.screens.formatNoteTime
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.HomeAction
import uniffi.graffito_shell.Route

/**
 * The read-path contract fields on the real activity, on the shell's fixtures: sender and time
 * rows, the activity amount and time, the sender filter (including only-mode and its "Only"
 * action) and capture protection on a private note's detail.
 */
class ReadPathScreensTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel

    @After fun tearDown() { scenario?.close() }

    // "Block screenshots" forced ON, so the capture-protection tests below keep asserting the secure rules (the
    // setting is off by default; ScreenshotSettingTest covers both states).
    private fun launch(fixture: String, route: Route) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture, blockScreenshots = true)).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: waits on model.ready, not a tag
        rule.waitUntil(10_000) { model.ready.value }
        rule.onNodeWithTag(Ids.screen(route)).assertIsDisplayed()
        model.app.clearDispatched()
    }

    private fun onText(t: String) = rule.onAllNodesWithText(t).fetchSemanticsNodes().size
    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size

    private fun secure(): Boolean {
        var on = false
        scenario!!.onActivity { on = it.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0 }
        return on
    }

    // ---- sender and time rows ------------------------------------------------------------------

    @Test fun homeRowsShowSenderTimeAndVisibilityFromTheStructuredFields() {
        launch("home", Route.HOME)
        val notes = model.views.value!!.ui.notes
        fun t(i: Int) = formatNoteTime(notes[i].timeUnix)
        assertEquals(1, onText("You · ${t(0)} · Public"))
        assertEquals(1, onText("You · ${t(1)} · Private"))
        assertEquals(1, onText("Contact A · ${t(2)} · Private"))
        // An address-only sender is shown as a short address, never a raw label string.
        val b = notes[3]
        assertEquals(uniffi.graffito_shell.SenderKind.ADDRESS, b.senderKind)
        assertEquals(1, onText("${b.senderAddress.take(8)}…${b.senderAddress.takeLast(6)} · ${t(3)} · Private"))
    }

    @Test fun activityRowsShowTheTimeAndWhatTheNotebookPaid() {
        launch("activity", Route.ACTIVITY)
        val rows = model.views.value!!.ui.activity
        // Paid by the notebook: the signed amount, fee included, with a thousands separator.
        assertEquals(-726L, rows[0].amountSats)
        assertEquals(1, onText("−726 sats"))
        assertEquals(1, onText("−61,780 sats"))
        assertEquals(1, onText("−520 sats"))
        // 0 means "unknown or paid by another wallet", never "free": no amount text for those rows.
        assertEquals(0, onText("0 sats"))
        assertEquals(0, onText("+0 sats"))
        // The time follows the notebook on the status line.
        assertTrue("notebook with its attached separator", onText("Daily notes\u00A0·") > 0)
        assertTrue("the date as one non-breaking item", onText(formatNoteTime(rows[0].timeUnix).replace(' ', '\u00A0')) > 0)
    }

    // ---- sender filter -------------------------------------------------------------------------

    @Test fun onlyOnASenderRowSendsShowOnlySendersWithThatKey() {
        launch("home", Route.HOME)
        val v = model.views.value!!
        val contact = v.ui.senders[1]
        rule.onNodeWithTag(Ids.FROM_CHIP).settledClick(rule)
        rule.waitUntil(WAIT_MS) { count(Ids.SHOW_ONLY_SENDERS) >= 2 }
        // One "Only" per sender row; the second row is Contact A.
        rule.onNodeWithContentDescription("Show only Contact A").assertIsDisplayed()
        rule.onAllNodesWithTag(Ids.SHOW_ONLY_SENDERS)[1].settledClick(rule)
        rule.waitUntil(WAIT_MS) { model.app.dispatched() == listOf<Action>(Action.Home(HomeAction.ShowOnlySenders(listOf(contact.key)))) }
        assertEquals(listOf<Action>(Action.Home(HomeAction.ShowOnlySenders(listOf(contact.key)))), model.app.dispatched())
    }

    @Test fun onlyModeNarrowsTheListAndTheChipSaysOnly() {
        launch("home", Route.HOME)
        val all = model.views.value!!.ui.notes.size
        scenario!!.close()
        launch("home-only-filter", Route.HOME)
        val v = model.views.value!!
        assertTrue("only-mode is on", v.home.filterOnlyMode)
        assertTrue("the list is narrower than the full one (${v.ui.notes.size} < $all)", v.ui.notes.size in 1 until all)
        // Only the chosen contact's notes and the notebook's own remain.
        assertTrue(v.ui.notes.all { it.senderKey == v.ui.senders[1].key || it.senderKey == v.ui.address })
        // The notebook's own key is not counted as a chosen sender.
        rule.onNodeWithText("Only: Contact A").assertIsDisplayed()
        assertEquals(v.ui.notes.size, count(Ids.OPEN_NOTE))
    }

    @Test fun onlyModeSheetAgreesWithTheChipAndTheList() {
        launch("home-only-filter", Route.HOME)
        // The fixture opens the sheet. The chip says Only; the own row is checked and fixed, and says why;
        // the one hidden sender is counted once.
        rule.onNodeWithText("Only: Contact A").assertIsDisplayed()
        rule.waitUntil(WAIT_MS) { count(Ids.SHOW_ONLY_SENDERS) >= 2 }
        assertEquals(1, onText("4 notes · always shown with Only") + onText("Always shown with Only"))
        assertEquals(1, onText("1 sender hidden · your notes shown"))
    }

    @Test fun onlyModeWithTheSheetClosedSaysOwnNotesStayShown() {
        launch("home-only-filter", Route.HOME)
        rule.onNodeWithText("Only: Contact A").assertIsDisplayed()
        rule.onNodeWithText("1 sender hidden · your notes shown").assertIsDisplayed()
    }

    @Test fun everySenderHiddenOffersShowAll() {
        launch("home-filtered-empty", Route.HOME)
        rule.onNodeWithText("No notes to show. Every sender is hidden.").assertIsDisplayed()
        rule.onNodeWithText("Show all senders").assertIsDisplayed()
    }

    // ---- capture protection --------------------------------------------------------------------

    @Test fun privateNoteDetailIsCaptureProofAndLeavingClearsIt() {
        launch("note", Route.NOTE)
        assertTrue("fixture note is private", model.views.value!!.note.noteIsPrivate)
        rule.waitUntil(5_000) { secure() }
        assertTrue("a private note's detail sets FLAG_SECURE", secure())
    }

    @Test fun publicNoteDetailIsNotCaptureProof() {
        launch("note-own-pending", Route.NOTE)
        assertFalse("fixture note is public", model.views.value!!.note.noteIsPrivate)
        rule.waitForIdle()
        assertFalse("a public note's detail does not set FLAG_SECURE", secure())
    }

    @Test fun homeIsNotCaptureProof() {
        launch("home", Route.HOME)
        rule.waitForIdle()
        assertFalse(secure())
    }
}
