package com.byteapps.graffito

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ActivityAction
import uniffi.graffito_shell.NoteAction
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.ViewInput

/**
 * Note detail in its pending and locked states: the stateless [GraffitoContent]
 * with the `note` fixture's views changed by hand (the shell's fixtures are all
 * confirmed) and a recording dispatch. The overflow menu shows Send again, and
 * the status line shows Speed up, only while the note is pending.
 */
class WaveTwoPendingNoteTest {
    @get:Rule val rule = createComposeRule()
    private var app: GraffitoApp? = null
    private val sent = mutableListOf<Action>()
    private val inputs = mutableListOf<ViewInput>()

    @After fun close() { app?.close() }

    private fun show(edit: (ScreenViews) -> ScreenViews) {
        val a = GraffitoApp.newFixture("note").also { app = it }
        val views = edit(ScreenViews.of(a))
        rule.setContent { GraffitoTheme { GraffitoContent(views, sent::add, inputs::add) } }
    }

    private fun pending(v: ScreenViews) = v.copy(
        note = v.note.copy(notePending = true, noteDetail = v.note.noteDetail.replace("height: 214540", "height: unconfirmed")),
    )

    @Test fun pendingNoteShowsSpeedUpAndSendAgain() {
        show(::pending)
        val id = app!!.ui().noteViewId
        rule.onNodeWithTag(Ids.NOTE_STATUS).assertIsDisplayed()
        rule.onNodeWithText("Pending · waiting for confirmation").assertIsDisplayed()
        rule.onNodeWithText("Unconfirmed").assertIsDisplayed()
        // Speed up: a text button at the end of the status line.
        rule.onNodeWithText("Speed up").assertIsDisplayed()
        rule.onNodeWithTag(Ids.ACT_BUMP_OPEN).performClick()
        rule.onNodeWithContentDescription("More options").performClick()
        rule.onNodeWithText("Send again").assertIsDisplayed()
        rule.onNodeWithTag(Ids.ACT_RETRY).performClick()
        assertEquals(
            listOf(Action.Activity(ActivityAction.ActBumpOpen(id, true)), Action.Ui(UiAction.ActRetry(id, true))),
            sent,
        )
    }

    @Test fun speedUpIsHiddenWhenTheActivityRowCannotBeBumped() {
        show { v ->
            val p = pending(v)
            val row = v.ui.activity.first().copy(refId = v.ui.noteViewId, isNote = true, pending = true, bumpable = false)
            p.copy(ui = p.ui.copy(activity = listOf(row)))
        }
        rule.onNodeWithText("Pending · waiting for confirmation").assertIsDisplayed()
        assertEquals(0, rule.onAllNodesWithTag(Ids.ACT_BUMP_OPEN).fetchSemanticsNodes().size)
        // Send again stays available.
        rule.onNodeWithContentDescription("More options").performClick()
        rule.onNodeWithText("Send again").assertIsDisplayed()
    }

    @Test fun confirmedNoteHasNeitherSpeedUpNorSendAgain() {
        show { it }
        rule.onNodeWithContentDescription("More options").performClick()
        assertEquals(0, rule.onAllNodesWithText("Send again").fetchSemanticsNodes().size)
        assertEquals(0, rule.onAllNodesWithText("Speed up").fetchSemanticsNodes().size)
    }

    @Test fun lockedNoteSendsThePassphraseAsASecretAndUnlocks() {
        show { v ->
            v.copy(
                ui = v.ui.copy(noteLocked = true, noteUnlockCaption = "This note is locked. Enter its passphrase to view it."),
                note = v.note.copy(noteUnlockNeedsPassword = true),
            )
        }
        rule.onNodeWithText("This note is locked. Enter its passphrase to view it.").assertIsDisplayed()
        rule.onNodeWithTag(Ids.NOTE_PASSPHRASE).performTextInput("regtest passphrase")
        rule.onNodeWithTag(Ids.NOTE_UNLOCK).performClick()
        assertEquals(listOf<ViewInput>(ViewInput.NoteUnlockPassphrase(RedactedSecret("regtest passphrase"))), inputs)
        assertEquals(listOf<Action>(Action.Note(NoteAction.UNLOCK_NOTE)), sent)
        // The secret's text is not in what a log line would print.
        assertEquals(false, inputs.toString().contains("regtest passphrase"))
    }
}
