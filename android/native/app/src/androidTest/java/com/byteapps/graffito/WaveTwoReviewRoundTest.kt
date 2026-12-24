package com.byteapps.graffito

import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.screens.noteKeys
import com.byteapps.graffito.ui.screens.rememberRefreshing
import com.byteapps.graffito.ui.screens.notebookPreview
import com.byteapps.graffito.ui.screens.notebookStats
import com.byteapps.graffito.ui.screens.fingerprintLine
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.HomeAction
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.ViewInput

/**
 * Review round 1: the notes list's filter, keys, load-more and refresh behaviour, the publish
 * Snackbar, and public keys' per-row state, all through the stateless [GraffitoContent] on
 * hand-edited fixture views with a recording dispatch.
 */
class WaveTwoReviewRoundTest {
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

    private fun onText(t: String) = rule.onAllNodesWithText(t).fetchSemanticsNodes().size
    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size

    // ---- keys ------------------------------------------------------------------------------------

    @Test fun twoRowsSharingANoteIdRenderWithoutDuplicateKeys() {
        val v = fixture("home")
        val own = v.ui.notes[1]
        val twin = own.copy(meta = "received private · block 214,000", badge = "confirmed")
        val dup = own.copy()
        show(v.copy(ui = v.ui.copy(notes = listOf(own, twin, dup) + v.ui.notes.drop(2))))
        // Compose throws on a duplicate lazy key while measuring; reaching here with three rows is the proof.
        assertTrue(count(Ids.homeNoteRow(0)) == 1 && count(Ids.homeNoteRow(1)) == 1 && count(Ids.homeNoteRow(2)) == 1)
        val keys = noteKeys(listOf(own, twin, dup))
        assertEquals(3, keys.toSet().size)
    }

    // ---- sender filter ---------------------------------------------------------------------------

    @Test fun onlyOneSenderThenANewSenderAppearsReadsAsTwoSendersAndTheSheetOffersShowAll() {
        val v = fixture("home")
        val s = v.ui.senders
        // "Only Contact A": the others excluded. Then a new sender (not excluded) shows up in the list.
        val extra = s[1].copy(key = "extra", label = "New sender", sub = "1 note", excluded = false)
        show(v.copy(ui = v.ui.copy(senders = listOf(s[0].copy(excluded = true), s[1], s[2].copy(excluded = true), extra))))
        rule.onNodeWithText("From: 2 senders").assertIsDisplayed().settledClick(rule)
        rule.onNodeWithText("Show notes from").assertIsDisplayed()
        rule.onNodeWithText("2 senders hidden").assertIsDisplayed()
        // The first row is "All senders" (indeterminate here); tapping it shows everyone.
        rule.onNodeWithText("All senders").assertIsDisplayed().settledClick(rule)
        // Only the excluded senders are touched.
        assertEquals(
            listOf<Action>(Action.Home(HomeAction.ToggleSender(s[0].key, false)), Action.Home(HomeAction.ToggleSender(s[2].key, false))),
            sent,
        )
    }

    @Test fun oneSenderHiddenShowsTheChipEvenWithASingleSender() {
        val v = fixture("home")
        show(v.copy(ui = v.ui.copy(senders = listOf(v.ui.senders[1].copy(excluded = true)))))
        rule.onNodeWithText("From: no senders").assertIsDisplayed()
        rule.onNodeWithText("1 sender hidden").assertIsDisplayed()
    }

    @Test fun anEmptyFilteredListSaysNotesAreHiddenAndOffersShowAll() {
        val v = fixture("home")
        show(v.copy(ui = v.ui.copy(notes = emptyList(), senders = listOf(v.ui.senders[1].copy(excluded = true), v.ui.senders[2].copy(excluded = true)))))
        rule.onNodeWithText("No notes to show. Every sender is hidden.").assertIsDisplayed()
        assertEquals("not the first-run text", 0, onText("No notes yet") + onText("Fund the address with Receive, then write one."))
        rule.onNodeWithText("Show all senders").settledClick(rule)
        assertEquals(
            listOf<Action>(Action.Home(HomeAction.ToggleSender(v.ui.senders[1].key, false)), Action.Home(HomeAction.ToggleSender(v.ui.senders[2].key, false))),
            sent,
        )
    }

    @Test fun anEmptyNotebookThatNeedsFundsMakesReceiveTheMainButton() {
        val v = fixture("home")
        val empty = v.copy(ui = v.ui.copy(notes = emptyList(), senders = emptyList(), watchOnly = false, status = ""), home = v.home.copy(needsFunding = true, notesTotal = 0, notesMore = 0))
        /** Whether the button's fill is the brand pair, which marks the main action and nothing else. */
        fun main(tag: String): Boolean {
            val px = rule.onNodeWithTag(tag).captureToImage().toPixelMap()
            val c = px[px.width / 2, px.height / 6]
            return kotlin.math.abs(c.red - 0xF7 / 255f) < 0.02f && kotlin.math.abs(c.green - 0x93 / 255f) < 0.02f && kotlin.math.abs(c.blue - 0x1A / 255f) < 0.02f
        }
        fun mains() = main(Ids.HOME_ADDRESS) to main(Ids.COMPOSE_OPEN)
        show(empty)
        rule.onNodeWithText("No notes yet").assertIsDisplayed()
        rule.onNodeWithText("Fund the address with Receive, then write one.").assertIsDisplayed()
        assertEquals("one Receive", 1, onText("Receive"))
        assertEquals("needs funds: Receive leads", true to false, mains())
        for ((why, other) in listOf(
            "something can pay" to empty.copy(home = empty.home.copy(needsFunding = false)),
            "the list has notes" to empty.copy(ui = empty.ui.copy(notes = v.ui.notes)),
            "the notes are only hidden" to empty.copy(ui = empty.ui.copy(senders = listOf(v.ui.senders[1].copy(excluded = true)))),
        )) {
            views = other
            rule.waitForIdle()
            assertEquals(why, false to true, mains())
            assertEquals(why, 0, onText("Fund the address with Receive, then write one."))
        }
        views = empty
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.COMPOSE_OPEN).settledClick(rule)
        assertEquals("the weaker button still writes", 1, sent.size)
        rule.onNodeWithTag(Ids.HOME_ADDRESS).settledClick(rule)
        rule.waitUntil(5_000) { count(Ids.MODAL_QR_ZOOM) == 1 }
        assertEquals("Receive only opens its sheet", 1, sent.size)
    }

    @Test fun senderCheckboxesKeepTheSheetOpenAndDispatchOnlyChanges() {
        val v = fixture("home")
        val s = v.ui.senders
        show(v)
        rule.onNodeWithText("From").settledClick(rule)
        rule.onNodeWithText("Contact A").settledClick(rule)
        rule.onNodeWithText("Show notes from").assertIsDisplayed()
        assertEquals(listOf<Action>(Action.Home(HomeAction.ToggleSender(s[1].key, true))), sent)
        // Partial now: "All senders" shows everyone again, one action for the one that changed.
        rule.onNodeWithText("All senders").settledClick(rule)
        assertEquals(2, sent.size)
        assertEquals(Action.Home(HomeAction.ToggleSender(s[1].key, false)), sent[1])
        // All shown: tapping "All senders" again changes nothing.
        rule.onNodeWithText("All senders").settledClick(rule)
        assertEquals(2, sent.size)
        rule.onNodeWithText("Done").settledClick(rule)
        rule.waitUntil(5_000) { onText("Show notes from") == 0 }
    }

    @Test fun noCountHeaderAndNoSearchIconOnTheNotesList() {
        val v = fixture("home")
        show(v.copy(home = v.home.copy(notesTotal = 12, notesMore = 0)))
        assertEquals(0, onText("Notes · 12"))
        assertEquals(0, rule.onAllNodesWithContentDescription("Search senders").fetchSemanticsNodes().size)
    }

    @Test fun feeLineIsAMenuHeaderNotAnItem() {
        show(fixture("activity"))
        rule.onAllNodesWithContentDescription("Transaction options")[0].settledClick(rule)
        rule.onNodeWithText("Fee 396 sats · 2.0 sat/vB").assertIsDisplayed()
        assertEquals("fee helper", "Fee 396 sats · 2.0 sat/vB", com.byteapps.graffito.ui.screens.feeHeader("2.0 sat/vB · 396 sats"))
    }

    // ---- load more -------------------------------------------------------------------------------

    @Test fun loadMoreFiresOncePerMoreTotalPairAndAgainWhenTheFilterChangesThem() {
        val v = fixture("home")
        val more = v.copy(home = v.home.copy(notesMore = 5, notesTotal = 12))
        show(more)
        rule.waitForIdle()
        assertEquals(listOf<Action>(Action.Ui(UiAction.NotesLoadMore)), sent)
        // Same pair, more recomposition: no second request.
        rule.runOnIdle { views = more.copy(ui = more.ui.copy(status = "x")) }
        rule.waitForIdle()
        assertEquals(1, sent.size)
        // A filter change alters the total: the tail is requested again.
        rule.runOnIdle { views = more.copy(home = more.home.copy(notesMore = 5, notesTotal = 9)) }
        rule.waitForIdle()
        assertEquals(2, sent.size)
    }

    @Test fun loadMoreDoesNotFireWhenThereIsNothingMore() {
        show(fixture("home"))
        rule.waitForIdle()
        assertTrue(sent.isEmpty())
    }

    // ---- publish snackbar ------------------------------------------------------------------------

    @Test fun publishSnackbarFollowsPublishedSeqOnceAndNeverOnStartOrRepaint() {
        val v = fixture("home")
        // Starting with a nonzero seq (a revisit or a restart): the first value only seeds, no Snackbar.
        val seeded = v.copy(home = v.home.copy(publishedSeq = 3uL))
        show(seeded)
        rule.waitForIdle()
        assertEquals(0, onText("Note published."))
        // A repaint with the same seq (a scan page, a status line) says nothing.
        rule.runOnIdle { views = seeded.copy(ui = seeded.ui.copy(status = "x")) }
        rule.waitForIdle()
        assertEquals(0, onText("Note published."))
        // The shell bumps it when a publish is accepted: the notice shows once, tagged.
        rule.runOnIdle { views = seeded.copy(home = seeded.home.copy(publishedSeq = 4uL)) }
        rule.waitUntil(5_000) { rule.onAllNodesWithTag(Ids.PUBLISHED_NOTICE).fetchSemanticsNodes().size == 1 }
        assertEquals(1, onText("Note published."))
        // Going back to the old value and forward again to a value already shown does not repeat it.
        rule.mainClock.autoAdvance = true
        rule.runOnIdle { views = seeded.copy(home = seeded.home.copy(publishedSeq = 4uL), ui = seeded.ui.copy(status = "y")) }
        rule.waitForIdle()
        assertTrue(onText("Note published.") <= 1)
    }

    // ---- refresh indicator -----------------------------------------------------------------------

    @Test fun refreshIndicatorEndsByItselfWhenTheShellNeverGoesBusy() {
        var busy by mutableStateOf(false)
        rule.mainClock.autoAdvance = false
        rule.setContent {
            val (refreshing, start) = rememberRefreshing(busy, giveUpMs = 1000)
            Column { Text(if (refreshing) "spinning" else "idle"); Button(onClick = start) { Text("pull") } }
        }
        rule.onNodeWithText("pull").settledClick(rule)
        rule.mainClock.advanceTimeBy(100)
        rule.onNodeWithText("spinning").assertIsDisplayed()
        rule.mainClock.advanceTimeBy(1500)
        rule.onNodeWithText("idle").assertIsDisplayed()
    }

    @Test fun refreshIndicatorHoldsWhileBusyThenEnds() {
        var busy by mutableStateOf(false)
        rule.mainClock.autoAdvance = false
        rule.setContent {
            val (refreshing, start) = rememberRefreshing(busy, giveUpMs = 1000)
            Column { Text(if (refreshing) "spinning" else "idle"); Button(onClick = start) { Text("pull") } }
        }
        rule.onNodeWithText("pull").settledClick(rule)
        rule.mainClock.advanceTimeBy(100)
        busy = true
        rule.mainClock.advanceTimeBy(5000)
        rule.onNodeWithText("spinning").assertIsDisplayed()
        busy = false
        rule.mainClock.advanceTimeBy(100)
        rule.onNodeWithText("idle").assertIsDisplayed()
    }

    // ---- public keys -----------------------------------------------------------------------------

    @Test fun publicKeyRowExpansionFollowsTheRowLabelWhenTheOrderChanges() {
        val v = fixture("public-keys")
        show(v)
        val rows = v.publicKeys.revealPublicRows
        rule.onNodeWithText(rows[1].label).performScrollTo().settledClick(rule)
        assertEquals(2, count(Ids.PUBLIC_KEY_VALUE))
        // The same rows in the other order: each keeps its own open or closed state.
        rule.runOnIdle { views = v.copy(publicKeys = v.publicKeys.copy(revealPublicRows = rows.reversed())) }
        rule.waitForIdle()
        assertEquals(2, count(Ids.PUBLIC_KEY_VALUE))
        // Collapse the first-listed label: only the other stays open.
        rule.onNodeWithText(rows[0].label).performScrollTo().settledClick(rule)
        assertEquals(1, count(Ids.PUBLIC_KEY_VALUE))
    }

    @Test fun tappingAPublicKeyQrWritesTheZoomFlagAndTheZoomShowsThatRowsCode() {
        val v = fixture("public-keys")
        show(v)
        val rows = v.publicKeys.revealPublicRows
        rule.onNodeWithText(rows[1].label).performScrollTo().settledClick(rule)
        rule.onNodeWithContentDescription("QR code of ${rows[1].label}. Tap to enlarge.").performScrollTo().settledClick(rule)
        assertEquals(listOf<ViewInput>(ViewInput.QrZoomOpen(true)), inputs)
        rule.runOnIdle { views = v.copy(modals = listOf(Modal.QR_ZOOM)) }
        rule.waitForIdle()
        rule.onNodeWithContentDescription("Enlarged QR code of ${rows[1].label}").assertIsDisplayed()
    }

    // ---- small pure helpers ----------------------------------------------------------------------

    @Test fun notebookLineAndFingerprintWording() {
        assertEquals("184,220 sats · 6 notes", notebookStats("bcrt1qexamp…f4d2 · 184,220 sats · 6 notes"))
        assertEquals("Private note", notebookPreview("(encrypted)"))
        assertEquals("Key fingerprint 73c5da0a · Account 0", fingerprintLine("73c5da0a · account 0"))
    }
}
