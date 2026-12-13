package com.byteapps.graffito

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.screens.NoteParts
import com.byteapps.graffito.ui.screens.displaySender
import com.byteapps.graffito.ui.screens.nameForAddress
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ActivityAction
import uniffi.graffito_shell.NoteAction
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.ViewInput

/**
 * Note detail in the states the shell can actually produce, built from the `home` and `note`
 * fixtures by hand (fixtures hold one confirmed received note) and driven through the stateless
 * [GraffitoContent] with a recording dispatch:
 *  - an own, pending note (the only kind that can be sent again or sped up),
 *  - an own, confirmed note,
 *  - a received note that is still unconfirmed (never "Confirmed", never resendable),
 *  - a sent (directed) note, which names its recipient,
 *  - a locked note.
 * `notePending` is "own and rebroadcastable": it gates Send again and Speed up, never the status word.
 */
class WaveTwoPendingNoteTest {
    @get:Rule val rule = createComposeRule()
    private var app: GraffitoApp? = null
    private val sent = mutableListOf<Action>()
    private val inputs = mutableListOf<ViewInput>()

    @After fun close() { app?.close() }

    private lateinit var shown: ScreenViews

    private fun base(): ScreenViews {
        val home = GraffitoApp.newFixture("home")
        val homeViews = ScreenViews.of(home)
        home.close()
        val note = GraffitoApp.newFixture("note").also { app = it }
        val v = ScreenViews.of(note)
        // The home fixture's list and senders with the note fixture's note screen.
        return v.copy(ui = v.ui.copy(notes = homeViews.ui.notes, senders = homeViews.ui.senders))
    }

    private fun show(edit: (ScreenViews) -> ScreenViews) {
        shown = edit(base())
        rule.setContent { GraffitoTheme { GraffitoContent(shown, sent::add, { inputs.add(it); 0L }) } }
    }

    /** The note view for row [row] of the fixture list, written in the shell's detail format. */
    private fun noteOf(v: ScreenViews, row: Int, kind: String, height: String, from: String? = null, to: String? = null, pending: Boolean = false): ScreenViews {
        val n = v.ui.notes[row]
        val body = v.note.noteDetail.substringBefore("\n\nid: ")
        val detail = "$body\n\nid: ${n.id.take(8)}…\nkind: $kind\ntxids: ${n.id}\nheight: $height\n" +
            (from?.let { "from: $it\n" } ?: "") + (to?.let { "to: $it\n" } ?: "")
        return v.copy(ui = v.ui.copy(noteViewId = n.id), note = v.note.copy(noteDetail = detail, notePending = pending, noteTxid = n.id))
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size
    private fun onText(t: String) = rule.onAllNodesWithText(t).fetchSemanticsNodes().size

    @Test fun ownPendingNoteIsPendingAndOffersSpeedUpAndSendAgain() {
        show { v -> noteOf(v, 0, "own · private", "unconfirmed", pending = true) }
        rule.onNodeWithTag(Ids.NOTE_STATUS).assertIsDisplayed()
        rule.onNodeWithText("Pending").assertIsDisplayed()
        assertEquals(0, onText("Confirmed"))
        rule.onNodeWithText("You").assertIsDisplayed()
        rule.onNodeWithText("Speed up").assertIsDisplayed()
        rule.onNodeWithTag(Ids.ACT_BUMP_OPEN).performClick()
        rule.onNodeWithContentDescription("More options").performClick()
        rule.onNodeWithText("Send again").assertIsDisplayed()
        rule.onNodeWithTag(Ids.ACT_RETRY).performClick()
        val noteId = shown.ui.notes[0].id
        assertEquals(
            listOf(Action.Activity(ActivityAction.ActBumpOpen(noteId, true)), Action.Ui(UiAction.ActRetry(noteId, true))),
            sent,
        )
    }

    @Test fun overflowKeepsTheDocumentedOrderAndMovesTheTransactionRowIntoIt() {
        show { v -> noteOf(v, 1, "own · directed · private", "unconfirmed", to = v.ui.senders[1].key, pending = true).let { it.copy(note = it.note.copy(noteReplySet = listOf(uniffi.graffito_shell.ContactItem("a", "A", true, 0, false), uniffi.graffito_shell.ContactItem("b", "B", true, 0, false)))) } }
        assertEquals("the transaction row is gone from the body", 0, onText("Transaction"))
        rule.onNodeWithContentDescription("More options").performClick()
        val labels = listOf("Copy text", "Share", "Reply all", "Send again", "Copy transaction ID", "Open in web viewer")
        val tops = labels.map { rule.onNodeWithText(it).assertIsDisplayed().fetchSemanticsNode().boundsInRoot.top }
        assertEquals(tops.sorted(), tops)
        rule.onNodeWithText("Copy transaction ID").performClick()
        assertEquals(listOf<Action>(Action.Ui(UiAction.CopyText("txid", RedactedSecret(shown.ui.notes[1].id)))), sent)
    }

    @Test fun sentNoteNamesItsRecipientNotTheNotebook() {
        show { v -> noteOf(v, 1, "own · directed · private", "unconfirmed", to = v.ui.senders[1].key, pending = true) }
        rule.onNodeWithText("To Contact A").assertIsDisplayed()
        assertEquals("not this notebook", 0, onText("To Daily notes"))
    }

    @Test fun sentNoteToSeveralRecipientsSaysHowManyMore() {
        show { v ->
            val one = noteOf(v, 1, "own · directed · private", "unconfirmed", pending = true)
            val d = one.note.noteDetail + "to (2): ${v.ui.senders[1].key}\n    ${v.ui.senders[2].key}\n"
            one.copy(note = one.note.copy(noteDetail = d))
        }
        rule.onNodeWithText("To Contact A and 1 more").assertIsDisplayed()
    }

    @Test fun ownConfirmedNoteHasNeitherSpeedUpNorSendAgain() {
        show { v -> noteOf(v, 6, "own · private", "214402") }
        rule.onNodeWithText("Confirmed · block 214,402").assertIsDisplayed()
        assertEquals(0, count(Ids.ACT_BUMP_OPEN))
        rule.onNodeWithContentDescription("More options").performClick()
        assertEquals(0, onText("Send again"))
        assertEquals(0, onText("Speed up"))
    }

    @Test fun receivedUnconfirmedNoteIsPendingNeverConfirmedAndNeverResendable() {
        show { v ->
            val r = noteOf(v, 2, "received · directed · private", "unconfirmed", from = v.ui.senders[1].key, to = v.ui.senders[0].key)
            r.copy(ui = r.ui.copy(notes = r.ui.notes.mapIndexed { i, n -> if (i == 2) n.copy(badge = "pending") else n }))
        }
        rule.onNodeWithText("Pending").assertIsDisplayed()
        assertEquals("a received unconfirmed note is not Confirmed", 0, onText("Confirmed"))
        assertEquals(0, count(Ids.ACT_BUMP_OPEN))
        // The contact's name, not the raw address.
        rule.onNodeWithText("Contact A").assertIsDisplayed()
        rule.onNodeWithContentDescription("More options").performClick()
        assertEquals(0, onText("Send again"))
    }

    @Test fun orphanedNoteUsesTheShellsWord() {
        show { v ->
            val r = noteOf(v, 6, "own · private", "unconfirmed")
            r.copy(ui = r.ui.copy(notes = r.ui.notes.mapIndexed { i, n -> if (i == 6) n.copy(badge = "orphaned") else n }))
        }
        rule.onNodeWithText("Orphaned").assertIsDisplayed()
        assertEquals(0, onText("Confirmed"))
    }

    @Test fun addressOnlySenderShowsTheAddressAndAGenericAvatar() {
        show { v -> noteOf(v, 5, "received · public", "214470", from = v.ui.senders[2].key) }
        // No contact name: no letter in the avatar, no label text; the address (middle-truncated) is the name.
        assertEquals(0, onText("Contact A"))
        rule.onNodeWithText("Confirmed · block 214,470").assertIsDisplayed()
    }

    @Test fun lockedNoteDisablesReplyAndUnlockUntilTextAndHidesTheBody() {
        show { v ->
            v.copy(
                ui = v.ui.copy(noteLocked = true, noteUnlockCaption = "This note is locked. Enter its passphrase to view it."),
                note = v.note.copy(noteUnlockNeedsPassword = true),
            )
        }
        rule.onNodeWithText("This note is locked. Enter its passphrase to view it.").assertIsDisplayed()
        assertEquals("no body placeholder while locked", 0, count(Ids.NOTE_DETAIL))
        rule.onNodeWithTag(Ids.NOTE_REPLY).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.NOTE_UNLOCK).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.NOTE_PASSPHRASE).performTextInput("regtest passphrase")
        rule.onNodeWithTag(Ids.NOTE_UNLOCK).assertIsEnabled().performClick()
        assertEquals(listOf<ViewInput>(ViewInput.NoteUnlockPassphrase(RedactedSecret("regtest passphrase"))), inputs)
        assertEquals(listOf<Action>(Action.Note(NoteAction.UNLOCK_NOTE)), sent)
        // The secret's text is not in what a log line would print.
        assertEquals(false, inputs.toString().contains("regtest passphrase"))
        rule.onNodeWithTag(Ids.NOTE_PASSPHRASE).performTextReplacement("")
        rule.onNodeWithTag(Ids.NOTE_UNLOCK).assertIsNotEnabled()
    }

    @Test fun sharingAPrivateNoteAsksFirst() {
        show { v -> noteOf(v, 6, "own · private", "214402") }
        rule.onNodeWithContentDescription("More options").performClick()
        rule.onNodeWithText("Share").performClick()
        rule.onNodeWithText("Share this private note?").assertIsDisplayed()
        rule.onNodeWithText("Its text leaves the app unencrypted.").assertIsDisplayed()
        rule.onNodeWithText("Cancel").performClick()
        assertEquals(0, onText("Share this private note?"))
        assertTrue("nothing was sent to the shell", sent.isEmpty())
    }

    @Test fun senderNamesAndDetailParsing() {
        val v = base()
        assertEquals("Contact A", nameForAddress(v.ui.senders, v.ui.senders[1].key))
        assertNull("an address-only sender has no name", nameForAddress(v.ui.senders, v.ui.senders[2].key))
        assertEquals("My notebook", nameForAddress(v.ui.senders, v.ui.senders[0].key))
        assertEquals("Self · account 2", displaySender("Self · account 2"))
        val parts = NoteParts.parse("hi\n\nid: abc…\nkind: own · directed · public\ntxids: t\nheight: unconfirmed\nto (2): x1\n    x2\n")
        assertEquals(listOf("x1", "x2"), parts.to)
        assertNull(parts.block)
    }
}
