package com.byteapps.graffito

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.screens.LinkTarget
import com.byteapps.graffito.ui.screens.displaySender
import com.byteapps.graffito.ui.screens.formatNoteTime
import com.byteapps.graffito.ui.screens.formatSatsPaid
import com.byteapps.graffito.ui.screens.openLinkLabel
import com.byteapps.graffito.ui.screens.senderName
import com.byteapps.graffito.ui.screens.nameForAddress
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ActivityAction
import uniffi.graffito_shell.NoteAction
import uniffi.graffito_shell.NoteStatus
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.ViewInput

/**
 * Note detail in the states the shell can actually produce: the shell's own read-path fixtures
 * (`note`, `note-own-pending`, `note-sent-two-recipients`, `note-received-unconfirmed`,
 * `note-locked`, `note-orphaned`) driven through the stateless [GraffitoContent] with a recording
 * dispatch. Every value on screen is a structured field of the note view; Send again follows
 * `noteCanResend` and Speed up follows `noteBumpable`, and neither decides the status word.
 */
class WaveTwoPendingNoteTest {
    @get:Rule val rule = createComposeRule()
    private val sent = mutableListOf<Action>()
    private val inputs = mutableListOf<ViewInput>()

    private lateinit var shown: ScreenViews

    private fun fixture(name: String): ScreenViews = GraffitoApp.newFixture(name).let { ScreenViews.of(it).also { _ -> it.close() } }

    private fun show(name: String, edit: (ScreenViews) -> ScreenViews = { it }) {
        shown = edit(fixture(name))
        rule.setContent { GraffitoTheme { GraffitoContent(shown, sent::add, { inputs.add(it); 0L }) } }
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size
    private fun onText(t: String) = rule.onAllNodesWithText(t).fetchSemanticsNodes().size

    @Test fun ownPendingNoteIsPendingAndOffersSpeedUpAndSendAgain() {
        show("note-own-pending")
        rule.onNodeWithTag(Ids.NOTE_STATUS).assertIsDisplayed()
        rule.onNodeWithText("Pending").assertIsDisplayed()
        assertEquals(0, onText("Confirmed"))
        rule.onNodeWithText("You").assertIsDisplayed()
        rule.onNodeWithText("Speed up").assertIsDisplayed()
        rule.onNodeWithTag(Ids.ACT_BUMP_OPEN).settledClick(rule)
        rule.onNodeWithContentDescription("More options").settledClick(rule)
        rule.onNodeWithText("Send again").assertIsDisplayed()
        rule.onNodeWithTag(Ids.ACT_RETRY).settledClick(rule)
        val noteId = shown.ui.noteViewId
        assertEquals(
            listOf(Action.Activity(ActivityAction.ActBumpOpen(noteId, true)), Action.Ui(UiAction.ActRetry(noteId, true))),
            sent,
        )
    }

    @Test fun speedUpAndSendAgainFollowTheShellsOwnFlagsNotThePendingWord() {
        // Pending, but the shell says it cannot be bumped or resent (e.g. funded from another wallet).
        show("note-own-pending") { v -> v.copy(note = v.note.copy(noteBumpable = false, noteCanResend = false)) }
        rule.onNodeWithText("Pending").assertIsDisplayed()
        assertEquals(0, count(Ids.ACT_BUMP_OPEN))
        rule.onNodeWithContentDescription("More options").settledClick(rule)
        assertEquals(0, onText("Send again"))
    }

    @Test fun overflowKeepsTheDocumentedOrderAndMovesTheTransactionRowIntoIt() {
        show("note-own-pending") { v ->
            v.copy(note = v.note.copy(noteReplySet = listOf(uniffi.graffito_shell.ContactItem("a", "A", true, 0, false), uniffi.graffito_shell.ContactItem("b", "B", true, 0, false))))
        }
        assertEquals("the transaction row is gone from the body", 0, onText("Transaction"))
        rule.onNodeWithContentDescription("More options").settledClick(rule)
        val labels = listOf("Copy text", "Share", "Reply all", "Send again", "Copy transaction ID", "Open in web viewer")
        val tops = labels.map { rule.onNodeWithText(it).assertIsDisplayed().fetchSemanticsNode().boundsInRoot.top }
        assertEquals(tops.sorted(), tops)
        rule.onNodeWithText("Copy transaction ID").settledClick(rule)
        assertEquals(listOf<Action>(Action.Ui(UiAction.CopyText("txid", RedactedSecret(shown.note.noteTxid)))), sent)
    }

    @Test fun sentNoteNamesItsRecipientNotTheNotebook() {
        show("note-own-pending") { v ->
            v.copy(note = v.note.copy(noteIsDirected = true, noteRecipients = listOf(uniffi.graffito_shell.NoteParty("Contact A", "bcrt1qrecipient"))))
        }
        rule.onNodeWithText("To Contact A").assertIsDisplayed()
        assertEquals("not this notebook", 0, onText("To Daily notes"))
    }

    @Test fun sentNoteToSeveralRecipientsSaysHowManyMore() {
        show("note-sent-two-recipients")
        rule.onNodeWithText("To Contact A and 1 more").assertIsDisplayed()
    }

    @Test fun ownConfirmedNoteHasNeitherSpeedUpNorSendAgain() {
        show("note-sent-two-recipients")
        rule.onNodeWithText("Confirmed · block 214,530").assertIsDisplayed()
        assertEquals(0, count(Ids.ACT_BUMP_OPEN))
        rule.onNodeWithContentDescription("More options").settledClick(rule)
        assertEquals(0, onText("Send again"))
        assertEquals(0, onText("Speed up"))
    }

    @Test fun receivedUnconfirmedNoteIsPendingNeverConfirmedNeverResendableAndHasNoTime() {
        show("note-received-unconfirmed")
        rule.onNodeWithText("Pending").assertIsDisplayed()
        assertEquals("a received unconfirmed note is not Confirmed", 0, onText("Confirmed"))
        assertEquals(0, count(Ids.ACT_BUMP_OPEN))
        assertEquals("the shell has no time for it, so none is shown", 0, shown.note.noteTimeUnix)
        assertEquals("", com.byteapps.graffito.ui.screens.formatNoteDateTime(shown.note.noteTimeUnix))
        rule.onNodeWithContentDescription("More options").settledClick(rule)
        assertEquals(0, onText("Send again"))
    }

    @Test fun orphanedNoteUsesTheTypedStatus() {
        show("note-orphaned")
        rule.onNodeWithText("Can't be published").assertIsDisplayed()
        assertEquals("jargon", 0, onText("Orphaned"))
        assertEquals(0, onText("Confirmed"))
    }

    @Test fun orphanedAndDroppedNotesExplainThemselvesAndOfferOnlyWhatTheShellAccepts() {
        val orphanedWhy = "This note's coins were spent by another transaction, so it can't be published. To publish it, write it again."
        show("note-orphaned")
        rule.onNodeWithText(orphanedWhy).assertIsDisplayed()
        assertEquals("the shell does not accept Send again here", false, shown.note.noteCanResend)
        assertEquals(0, count(Ids.ACT_RETRY))
        assertEquals(0, count(Ids.ACT_BUMP_OPEN))
        rule.onNodeWithContentDescription("More options").settledClick(rule)
        assertEquals(0, onText("Send again"))
    }

    @Test fun droppedNoteShowsItsExplanationAndSendAgainWhenTheShellAllowsIt() {
        val droppedWhy = "The network dropped this note, so it is not on the chain. Send it again to publish it."
        show("note-orphaned") { v -> v.copy(note = v.note.copy(noteStatus = uniffi.graffito_shell.NoteStatus.DROPPED, noteCanResend = true)) }
        rule.onNodeWithText("Dropped").assertIsDisplayed()
        rule.onNodeWithText(droppedWhy).assertIsDisplayed()
        rule.onNodeWithTag(Ids.ACT_RETRY).assertIsDisplayed().settledClick(rule)
        assertEquals(listOf<Action>(Action.Ui(UiAction.ActRetry(shown.ui.noteViewId, true))), sent)
        // One entry point only: the overflow menu does not repeat it.
        rule.onNodeWithContentDescription("More options").settledClick(rule)
        assertEquals(1, count(Ids.ACT_RETRY))
    }

    /** The shell never orphans a received note (it knows none of its coins); the text stays right if it ever does. */
    @Test fun aReceivedOrphanedNoteIsNotToldToWriteItAgain() {
        show("note-orphaned") { v -> v.copy(note = v.note.copy(noteIsOwn = false)) }
        rule.onNodeWithText("This note's coins were spent by another transaction, so it can't be published.").assertIsDisplayed()
        assertEquals(0, rule.onAllNodesWithText("write it again", substring = true).fetchSemanticsNodes().size)
    }

    @Test fun aDroppedNoteThatCannotBeSentAgainDoesNotSaySo() {
        show("note-orphaned") { v -> v.copy(note = v.note.copy(noteStatus = NoteStatus.DROPPED, noteCanResend = false)) }
        rule.onNodeWithText("The network dropped this note, so it is not on the chain.").assertIsDisplayed()
        assertEquals("no advice without its button", 0, rule.onAllNodesWithText("Send it again", substring = true).fetchSemanticsNodes().size)
        assertEquals(0, count(Ids.ACT_RETRY))
        rule.onNodeWithContentDescription("More options").settledClick(rule)
        assertEquals(0, count(Ids.ACT_RETRY))
    }

    /** The shell allows Send again in every state here: it is under the status of a Dropped or Orphaned note, else in the menu, never both. */
    @Test fun sendAgainIsInOnePlaceOnly() {
        var views by mutableStateOf(fixture("note-orphaned"))
        rule.setContent { GraffitoTheme { GraffitoContent(views, sent::add, { 0L }) } }
        val places = listOf(NoteStatus.DROPPED to 1, NoteStatus.ORPHANED to 1, NoteStatus.PENDING to 0, NoteStatus.CONFIRMED to 0)
        fun set(s: NoteStatus) {
            views = views.copy(note = views.note.copy(noteStatus = s, noteCanResend = true))
            rule.waitForIdle()
        }
        for ((status, onPage) in places) { set(status); assertEquals("$status: under the status", onPage, count(Ids.ACT_RETRY)) }
        // The menu stays open while the note's state changes under it.
        rule.onNodeWithContentDescription("More options").settledClick(rule)
        for ((status, _) in places) {
            set(status)
            rule.onNodeWithText("Copy text").assertIsDisplayed()
            assertEquals("$status: once with the menu open", 1, count(Ids.ACT_RETRY))
        }
    }

    /** Orphaned and Dropped: the icon has the error colour, the words do not. The icon has no semantics, so its pixels are read. */
    @Test fun aBadStatusHasItsColourOnItsIconAndNotOnTheWords() {
        var views by mutableStateOf(fixture("note-orphaned"))
        var error = Color.Unspecified
        rule.setContent {
            GraffitoTheme {
                error = MaterialTheme.colorScheme.error
                GraffitoContent(views, sent::add, { 0L })
            }
        }
        fun colourOf(node: SemanticsNodeInteraction): Color {
            val out = mutableListOf<TextLayoutResult>()
            node.assertIsDisplayed().performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(out) }
            return out.single().layoutInput.style.color
        }
        for ((status, why) in listOf(
            NoteStatus.ORPHANED to "This note's coins were spent by another transaction, so it can't be published. To publish it, write it again.",
            NoteStatus.DROPPED to "The network dropped this note, so it is not on the chain.",
        )) {
            views = views.copy(note = views.note.copy(noteStatus = status))
            rule.waitForIdle()
            assertTrue("$status: the word is not in the error colour", colourOf(rule.onNodeWithTag(Ids.NOTE_STATUS)) != error)
            assertTrue("$status: nor is the sentence", colourOf(rule.onNodeWithText(why)) != error)
            // Left of the word, on its line: how wide is what has the icon's colour, and is there a mark in its middle?
            val word = rule.onNodeWithTag(Ids.NOTE_STATUS).fetchSemanticsNode().boundsInRoot
            val px = rule.onRoot().captureToImage().toPixelMap()
            fun has(x: Int, y: Int, c: Color): Boolean = px[x, y].let {
                kotlin.math.abs(it.red - c.red) < 0.02f && kotlin.math.abs(it.green - c.green) < 0.02f && kotlin.math.abs(it.blue - c.blue) < 0.02f
            }
            val rows = word.top.toInt() until word.bottom.toInt()
            val columns = (0 until word.left.toInt()).filter { x -> rows.any { y -> has(x, y, error) } }
            assertTrue("$status: something left of the word has the icon's colour", columns.isNotEmpty())
            val dp = with(rule.density) { (columns.last() - columns.first() + 1).toDp().value }
            assertTrue("$status: an icon, not an 8 dp dot ($dp dp)", dp > 12f)
            val middle = (columns.first() + columns.last()) / 2
            val inside = rows.filter { has(middle, it, error) }
            assertTrue("$status: the icon has the exclamation mark in it", (inside.first()..inside.last()).any { !has(middle, it, error) })
        }
    }

    @Test fun sendAgainOnADroppedNoteIsATonalButtonUnderTheExplanation() {
        var tonal = Color.Unspecified
        val v = fixture("note-orphaned")
        shown = v.copy(note = v.note.copy(noteStatus = NoteStatus.DROPPED, noteCanResend = true))
        rule.setContent {
            GraffitoTheme {
                tonal = MaterialTheme.colorScheme.secondaryContainer
                GraffitoContent(shown, sent::add, { 0L })
            }
        }
        val button = rule.onNodeWithTag(Ids.ACT_RETRY).assertIsDisplayed()
        val px = button.captureToImage().toPixelMap()
        val fill = px[px.width / 2, px.height / 6]
        assertTrue("the fill of a tonal button: $fill", kotlin.math.abs(fill.red - tonal.red) < 0.02f && kotlin.math.abs(fill.green - tonal.green) < 0.02f && kotlin.math.abs(fill.blue - tonal.blue) < 0.02f)
        val why = rule.onNodeWithText("The network dropped this note, so it is not on the chain. Send it again to publish it.").fetchSemanticsNode().boundsInRoot
        assertTrue("under the explanation", button.fetchSemanticsNode().boundsInRoot.top >= why.bottom)
    }

    @Test fun confirmedAndPendingNotesHaveNoExplanationLine() {
        show("note-own-pending")
        assertEquals(0, rule.onAllNodesWithText("The network dropped this note", substring = true).fetchSemanticsNodes().size)
        assertEquals(0, rule.onAllNodesWithText("spent by another transaction", substring = true).fetchSemanticsNodes().size)
    }

    @Test fun addressOnlySenderShowsNoContactNameAndAGenericAvatar() {
        show("note-received-unconfirmed")
        // SenderKind.ADDRESS: no letter in the avatar, no contact label; the address (middle-truncated) is the name.
        assertEquals(uniffi.graffito_shell.SenderKind.ADDRESS, shown.note.noteSenderKind)
        assertEquals(0, onText("Contact A"))
        assertEquals(0, onText("Unknown sender"))
    }

    @Test fun contactSenderShowsItsNameAndTheNoteTime() {
        show("note")
        rule.onNodeWithText("Contact A").assertIsDisplayed()
        val time = com.byteapps.graffito.ui.screens.formatNoteDateTime(shown.note.noteTimeUnix)
        assertTrue("fixture time is set", time.isNotEmpty())
        rule.onNodeWithText(time).assertIsDisplayed()
        rule.onNodeWithText("Confirmed · block 214,540").assertIsDisplayed()
    }

    @Test fun lockedNoteDisablesReplyAndUnlockUntilTextAndHidesTheBody() {
        show("note-locked")
        rule.onNodeWithText("This note is locked. Enter its passphrase to view it.").assertIsDisplayed()
        assertEquals("no body placeholder while locked", 0, count(Ids.NOTE_DETAIL))
        rule.onNodeWithTag(Ids.NOTE_REPLY).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.NOTE_UNLOCK).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.NOTE_PASSPHRASE).performTextInput("regtest passphrase")
        rule.onNodeWithTag(Ids.NOTE_UNLOCK).assertIsEnabled().settledClick(rule)
        assertEquals(listOf<ViewInput>(ViewInput.NoteUnlockPassphrase(RedactedSecret("regtest passphrase"))), inputs)
        assertEquals(listOf<Action>(Action.Note(NoteAction.UNLOCK_NOTE)), sent)
        // The secret's text is not in what a log line would print.
        assertEquals(false, inputs.toString().contains("regtest passphrase"))
        rule.onNodeWithTag(Ids.NOTE_PASSPHRASE).performTextReplacement("")
        rule.onNodeWithTag(Ids.NOTE_UNLOCK).assertIsNotEnabled()
    }

    @Test fun passphraseIsHiddenByDefaultHasAnEyeAndDoneUnlocks() {
        show("note-locked")
        // The toggle's own state is the oracle (its description flips); the shown text is captured in the
        // note-locked-passphrase-shown screenshot.
        fun hidden() = rule.onAllNodesWithContentDescription("Show passphrase").fetchSemanticsNodes().isNotEmpty()
        rule.onNodeWithTag(Ids.NOTE_PASSPHRASE).performTextInput("regtest passphrase")
        assertTrue("hidden by default", hidden())
        rule.onNodeWithContentDescription("Show passphrase").settledClick(rule)
        assertTrue("the eye shows it", !hidden())
        rule.onNodeWithContentDescription("Hide passphrase").settledClick(rule)
        assertTrue("and hides it again", hidden())
        // The keyboard's Done key is Unlock.
        rule.onNodeWithTag(Ids.NOTE_PASSPHRASE).performImeAction()
        assertEquals(listOf<Action>(Action.Note(NoteAction.UNLOCK_NOTE)), sent)
    }

    @Test fun sharingAPrivateNoteAsksFirst() {
        show("note")
        rule.onNodeWithContentDescription("More options").settledClick(rule)
        rule.onNodeWithText("Share").settledClick(rule)
        rule.onNodeWithText("Share this private note?").assertIsDisplayed()
        rule.onNodeWithText("Its text leaves the app unencrypted.").assertIsDisplayed()
        rule.onNodeWithText("Cancel").settledClick(rule)
        assertEquals(0, onText("Share this private note?"))
        assertTrue("nothing was sent to the shell", sent.isEmpty())
    }

    @Test fun senderNamesFromTheStructuredKinds() {
        val v = fixture("home")
        assertEquals("Contact A", nameForAddress(v.ui.senders, v.ui.senders[1].key))
        assertNull("an address-only sender has no name", nameForAddress(v.ui.senders, v.ui.senders[2].key))
        assertEquals("My notebook", nameForAddress(v.ui.senders, v.ui.senders[0].key))
        assertEquals("Self · account 2", displaySender("Self · account 2"))
        assertEquals("You", senderName(uniffi.graffito_shell.SenderKind.OWN, "", "addr"))
        assertEquals("My notebook", senderName(uniffi.graffito_shell.SenderKind.SELF_OTHER, "Self · Daily notes", "addr"))
        assertEquals("Contact A", senderName(uniffi.graffito_shell.SenderKind.CONTACT, "Contact A", "bcrt1pxxxxxxxxxxxxxxxxxxxxxxxx"))
        assertEquals("bcrt1pxx…xxxxxx", senderName(uniffi.graffito_shell.SenderKind.ADDRESS, "", "bcrt1pxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"))
        assertEquals("Unknown sender", senderName(uniffi.graffito_shell.SenderKind.UNKNOWN, "", ""))
    }

    @Test fun timeSatsAndLinkLabelsFollowOneRuleEach() {
        val zone = java.time.ZoneId.of("UTC")
        val now = java.time.ZonedDateTime.of(2026, 12, 13, 15, 0, 0, 0, zone)
        val nowMs = now.toInstant().toEpochMilli()
        fun at(days: Long) = now.minusDays(days).toEpochSecond()
        assertEquals("", formatNoteTime(0, nowMs, zone))
        assertEquals("Yesterday", formatNoteTime(at(1), nowMs, zone))
        assertEquals("Oct 4", formatNoteTime(java.time.ZonedDateTime.of(2026, 10, 4, 9, 0, 0, 0, zone).toEpochSecond(), nowMs, zone))
        assertEquals("Dec 12, 2025", formatNoteTime(java.time.ZonedDateTime.of(2025, 12, 12, 9, 0, 0, 0, zone).toEpochSecond(), nowMs, zone))
        val today = formatNoteTime(now.minusHours(2).toEpochSecond(), nowMs, zone)
        assertTrue("today reads \"Today, <clock time>\" ($today)", today.startsWith("Today, ") && today.contains(":"))
        // 2026-12-13 is a Sunday; three days back is Thursday, within the week: the weekday.
        assertEquals("Thu", formatNoteTime(at(3), nowMs, zone))
        // Seven days back is no longer "this week": month and day.
        assertEquals("Dec 6", formatNoteTime(at(7), nowMs, zone))
        assertEquals("−1,234 sats", formatSatsPaid(-1234))
        assertEquals("", formatSatsPaid(0))
        assertEquals("Open in web viewer", openLinkLabel(LinkTarget.WEB_VIEWER))
        assertEquals("Open in explorer", openLinkLabel(LinkTarget.EXPLORER))
    }
}
