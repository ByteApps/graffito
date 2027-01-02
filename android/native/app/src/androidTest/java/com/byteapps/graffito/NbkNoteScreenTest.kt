package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import com.byteapps.graffito.ui.screens.nbk.isConfirmed
import com.byteapps.graffito.ui.screens.nbk.speaksOfSender
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkByYou
import uniffi.graffito_shell.NbkFields
import uniffi.graffito_shell.NbkFrom
import uniffi.graffito_shell.NbkMark
import uniffi.graffito_shell.NbkNotePassword
import uniffi.graffito_shell.NbkNoteView
import uniffi.graffito_shell.UiAction

/** Every fixture of the page of one note. */
val NBK_NOTE_PAGES = listOf("nbk-note-page") + listOf(
    "not-compared", "says", "unknown", "pick", "verified", "picked", "about", "about-unknown", "waiting", "names-another", "own", "locked",
    "marked-waiting", "asks-password", "wrong-password", "no-memory", "opening", "look-again", "opened", "closed-again",
).map { "nbk-note-page-$it" }

/** What the shell says beside the page (`copy::notebooks_cards`; held in `NbkLogicTest`). */
const val NBK_TYPE_AGAIN = "Graffito was locked. Type the password of the note again."
const val NBK_MARK_NOT_SAVED = "The mark was not saved. Try again."

/** The page while the notebook is locked: a public note stays, as in the shell. */
fun nbkLockedNotebook(v: NbkShown): NbkShown {
    val app = uniffi.graffito_ffi.GraffitoApp.newFixture("nbk-notebook-locked")
    return v.copy(notebook = app.nbk()).also { app.close() }
}

/** One note at the largest font: who it is from and never more than that, its marks, its sheets, and its password. */
class NbkNoteScreenTest : NbkLargeFontTest() {
    private fun has(text: String): Boolean = rule.onAllNodes(hasText(text, substring = true), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
    private fun wants(text: String) { if (text.isNotEmpty()) { s.reach(hasText(text)); assertTrue("missing: $text", has(text)) } }
    private fun node(t: String) = rule.onNodeWithTag(t)
    private fun inField(): String = node(Ids.NBK_NOTE_PASSWORD).fetchSemanticsNode().config.let { (it.getOrNull(SemanticsProperties.InputText) ?: it[SemanticsProperties.EditableText]).text }
    private fun typePassword(text: String) { node(Ids.NBK_NOTE_PASSWORD).performTextInput(text); rule.waitForIdle() }
    private fun NbkShown.page(change: (NbkNoteView) -> NbkNoteView) = copy(note = change(note))

    /** With "Block screenshots" on: only then is there a window that can be seen to be hidden. */
    private fun hiding(v: NbkShown) = v.also { s.launch(it, blocking = true) { c -> Math.abs(c.fontScale - 2f) < 0.01f && c.screenWidthDp == 360 } }

    /** A throwaway word for the field. */
    private val typed = "orange lamp 42"

    /** All that the shell says of the sender is on the page, the doubt once, and what it does not say is not. */
    @Test fun everyStateSaysWhatTheShellSays() {
        for (name in NBK_NOTE_PAGES) {
            val v = hiding(s.fixture(name))
            val n = v.note
            wants(n.note.fromLine)
            for (text in listOf(n.passwordTitle, n.passwordError)) if (!n.picking && !n.about.open) wants(text)
            // Locked, or gone: the head of the page says who, and nothing under it.
            val speaks = speaksOfSender(n)
            if (!speaks) assertEquals("$name: no block about the sender", 0, s.count(Ids.NBK_SENDER_TEXT))
            else for (text in listOf(n.senderTitle, n.senderText)) if (!n.picking && !n.about.open) wants(text)
            if (n.note.closed == null) assertTrue("$name: the text of the note", has(n.note.text)) else assertEquals("$name: no text", 0, s.count(Ids.NBK_NOTE_TEXT))
            val doubt = n.note.fromDetail
            if (doubt.isNotEmpty() && !n.about.open) {
                val times = rule.onAllNodes(hasText(doubt, substring = true), useUnmergedTree = true).fetchSemanticsNodes().size
                assertEquals("$name: the doubt is said once", if (speaks) 1 else 0, times)
            }
            assertEquals("$name: confirmed", isConfirmed(n), has("Sender confirmed"))
            assertEquals("$name: marked by the owner", n.note.byYou is NbkByYou.Verified, has("Verified by you"))
            // The windows over the page too.
            assertEquals("$name: secure", n.showsPrivateText || n.fields == NbkFields.TYPING, s.isSecure())
            assertFalse("$name: what the view has of a password is not drawn", has("blue kettle"))
            s.tapSending(tag(Ids.NAV_BACK).takeUnless { n.picking || n.about.open } ?: continue, Action.Ui(UiAction.NavBack))
        }
    }

    /** The check mark is for these fixtures and no other. */
    @Test fun theCheckMarkIsForASenderWithoutAnyDoubt() = assertEquals(
        listOf("", "-about", "-opened").map { "nbk-note-page$it" }, NBK_NOTE_PAGES.filter { isConfirmed(s.fixture(it).note) },
    )

    @Test fun whatTheOwnerCanSayOfTheSender() {
        val proven = launch("nbk-note-page-not-compared")
        s.tap(tag(Ids.NBK_COMPARE_WORDS), NbkAction.CompareWords((proven.note.note.from as NbkFrom.Contact).person.contact))
        s.tap(tag(Ids.NBK_ABOUT_SENDER), NbkAction.AboutSender(proven.note.note.id, true))
        s.tap(tag(Ids.NBK_ABOUT_SENDER_BUTTON), NbkAction.AboutSender(proven.note.note.id, true))
        assertEquals("nothing to mark", 0, s.count(Ids.NBK_MARK_VERIFIED) + s.count(Ids.NBK_PICK_SENDER) + s.count(Ids.NBK_UNMARK))

        val says = launch("nbk-note-page-says").note
        s.tap(tag(Ids.NBK_MARK_VERIFIED), NbkAction.MarkVerified(says.note.id, (says.note.from as NbkFrom.SaysItIsFrom).person.contact))
        val unknown = launch("nbk-note-page-unknown").note
        s.tap(tag(Ids.NBK_PICK_SENDER), NbkAction.PickSender(unknown.note.id, true))
        s.tap(tag(Ids.NBK_ABOUT_SENDER_BUTTON), NbkAction.AboutSender(unknown.note.id, true))
        for (name in listOf("nbk-note-page-verified", "nbk-note-page-picked", "nbk-note-page-marked-waiting")) {
            val marked = launch(name).note
            assertEquals(name, NbkMark.UNDO, marked.mark)
            s.tap(tag(Ids.NBK_UNMARK), NbkAction.Unmark(marked.note.id))
        }
        // An own note has no sender to ask about.
        launch("nbk-note-page-own")
        assertEquals(0, s.count(Ids.NBK_ABOUT_SENDER) + s.count(Ids.NBK_ABOUT_SENDER_BUTTON) + s.count(Ids.NBK_PICK_SENDER))
    }

    /** The button that takes a mark back stands where it was made: a double tap makes it, and does not take it back. */
    @Test fun aDoubleTapMarksOnce() {
        val v = launch("nbk-note-page-says")
        node(Ids.NBK_MARK_VERIFIED).performScrollTo()
        s.clear()
        node(Ids.NBK_MARK_VERIFIED).performTouchInput { doubleClick() }
        rule.waitForIdle()
        assertEquals(1, s.actions().size)
        rule.mainClock.autoAdvance = false
        try {
            s.set(v.page { s.fixture("nbk-note-page-verified").note.copy(note = s.fixture("nbk-note-page-verified").note.note.copy(id = v.note.note.id)) })
            repeat(4) { rule.mainClock.advanceTimeBy(16) }
            node(Ids.NBK_UNMARK).assertIsNotEnabled()
        } finally { rule.mainClock.autoAdvance = true }
        rule.waitUntil(WAIT_MS) { runCatching { node(Ids.NBK_UNMARK).assertIsEnabled() }.isSuccess }
    }

    @Test fun whoSentIt() {
        for (n in launch("nbk-note-page-pick").note.pick) {
            val v = launch("nbk-note-page-pick").note
            wants(v.pickTitle); wants(v.pickText)
            s.tap(tag(Ids.nbkPick(n.contact)) and inSheet(), NbkAction.MarkFrom(v.note.id, n.contact))
        }
        val v = launch("nbk-note-page-pick")
        TestEnv.systemBack()
        rule.waitUntil(WAIT_MS) { s.actions().isNotEmpty() }
        assertEquals(listOf(Action.Nbk(NbkAction.PickSender(v.note.note.id, false))), s.actions())
    }

    @Test fun aboutTheSender() {
        val v = launch("nbk-note-page-about").note
        wants(v.about.addressLabel); wants(v.about.addressNote)
        assertEquals(1, s.count(Ids.NBK_SENDER_ADDRESS))
        s.tap(tag(Ids.NBK_WRITE_TO) and inSheet(), NbkAction.WriteTo((v.note.from as NbkFrom.Contact).person.contact))
        assertEquals("a proven sender has no card to look for", 0, s.count(Ids.NBK_LOOK_AT_SENDER_CARD))

        val unknown = launch("nbk-note-page-about-unknown")
        wants(unknown.note.about.behindText)
        assertEquals("no letter to somebody unknown", 0, s.count(Ids.NBK_WRITE_TO))
        s.tap(tag(Ids.NBK_LOOK_AT_SENDER_CARD) and inSheet(), NbkAction.LookAtSenderCard(unknown.note.note.id))
        s.clear()
        TestEnv.systemBack()
        rule.waitUntil(WAIT_MS) { s.actions().isNotEmpty() }
        assertEquals(listOf(Action.Nbk(NbkAction.AboutSender(unknown.note.note.id, false))), s.actions())
    }

    /** With the sheet over it, a private note stays hidden; without private text neither is. */
    @Test fun theSheetIsAsSecureAsThePage() {
        for ((name, secure) in listOf("nbk-note-page-about" to true, "nbk-note-page-about-unknown" to false, "nbk-note-page-pick" to false)) {
            s.launch(s.fixture(name), blocking = true, overlays = com.byteapps.graffito.ui.OverlaySecurity(blockScreenshots = true)) { Math.abs(it.fontScale - 2f) < 0.01f && it.screenWidthDp == 360 }
            val sheet = rule.onAllNodes(hasText(s.fixture(name).note.let { if (it.picking) it.pickTitle else it.note.fromLine }) and inSheet()).fetchSemanticsNodes().first()
            val flags = ((sheet.root as android.view.View).rootView.layoutParams as android.view.WindowManager.LayoutParams).flags
            assertEquals(name, secure, flags and android.view.WindowManager.LayoutParams.FLAG_SECURE != 0)
            assertEquals(name, secure, s.isSecure())
        }
    }

    @Test fun thePasswordIsSentOnce() {
        val v = hiding(s.fixture("nbk-note-page-asks-password"))
        node(Ids.NBK_OPEN_WITH_PASSWORD).assertIsNotEnabled()
        typePassword(typed)
        s.clear()
        node(Ids.NBK_OPEN_WITH_PASSWORD).assertIsEnabled().performTouchInput { doubleClick() }
        rule.waitUntil(WAIT_MS) { s.actions().isNotEmpty() }
        rule.waitForIdle()
        assertEquals(listOf(Action.Nbk(NbkAction.OpenWithPassword(v.note.note.id, RedactedSecret(typed)))), s.actions())
        // The shell's answer: it is being tried. No field, and a button that does nothing.
        val opening = s.fixture("nbk-note-page-opening")
        s.show(v.copy(note = opening.note.copy(note = v.note.note)))
        assertEquals(0, s.count(Ids.NBK_NOTE_PASSWORD))
        wants(opening.note.passwordText)
        node(Ids.NBK_OPEN_WITH_PASSWORD).assertIsNotEnabled()
        assertTrue("still hidden", s.isSecure())
        assertEquals(1, s.actions().size)
        // A wrong one: an empty field, the reason under it, and nothing to send yet.
        val wrong = s.fixture("nbk-note-page-wrong-password")
        s.show(v.copy(note = wrong.note.copy(note = v.note.note)))
        rule.waitUntil(WAIT_MS) { s.count(Ids.NBK_NOTE_PASSWORD) == 1 }
        assertEquals("", inField())
        wants(wrong.note.passwordError)
        node(Ids.NBK_OPEN_WITH_PASSWORD).assertIsNotEnabled()
    }

    /** Done on the keyboard is the button: nothing without a password, and one try with one, also when it is pressed again. */
    @Test fun doneOnTheKeyboardOpensTheNote() {
        val v = launch("nbk-note-page-asks-password")
        s.clear()
        node(Ids.NBK_NOTE_PASSWORD).performImeAction()
        rule.waitForIdle()
        assertEquals("nothing typed", emptyList<Action>(), s.actions())
        typePassword(typed)
        node(Ids.NBK_NOTE_PASSWORD).performImeAction()
        rule.waitUntil(WAIT_MS) { s.actions().isNotEmpty() }
        rule.waitForIdle()
        // While it is tried there is no field to press it in.
        assertEquals(0, s.count(Ids.NBK_NOTE_PASSWORD))
        assertEquals(listOf(Action.Nbk(NbkAction.OpenWithPassword(v.note.note.id, RedactedSecret(typed)))), s.actions())
        assertFalse("still drawn", has(typed))
    }

    /** At this font the field comes before what is said of the sender, and why a try failed stands at the field and nowhere else. */
    @Test fun theFieldComesFirstAtALargeFont() {
        for (name in listOf("asks-password", "wrong-password", "no-memory")) {
            val v = launch("nbk-note-page-$name").note
            fun top(t: String) = node(t).fetchSemanticsNode().positionInRoot.y
            assertTrue(name, top(Ids.NBK_NOTE_PASSWORD) < top(Ids.NBK_SENDER_TEXT))
            val error = v.passwordError
            assertEquals(name, if (error.isEmpty()) 0 else 1, rule.onAllNodes(tag(Ids.NBK_PASSWORD_ERROR) and isNews, useUnmergedTree = true).fetchSemanticsNodes().size)
            if (error.isNotEmpty()) {
                assertEquals(name, 1, rule.onAllNodes(hasText(error), useUnmergedTree = true).fetchSemanticsNodes().size)
                rule.onNode(reason(error), useUnmergedTree = true).assertIsDisplayed()
            }
            // Too little memory says nothing against what was typed.
            assertEquals(name, name == "wrong-password", SemanticsProperties.Error in node(Ids.NBK_NOTE_PASSWORD).fetchSemanticsNode().config)
        }
    }

    /**
     * With the keyboard up and the reason of a failed try there, the whole field is in view over the bar, with as much of the reason as there is room
     * for, and the rest can be scrolled to. Once the reason comes while the field is being used, and once before the field is entered again.
     */
    @Test fun theFieldIsInViewWithTheKeyboardAndTheReason() {
        val before = TestEnv.getSetting("secure", "show_ime_with_hard_keyboard")
        TestEnv.shell("settings put secure show_ime_with_hard_keyboard 1")
        // All four are looked at before one is complained of.
        val wrong = mutableListOf<String>()
        try {
            for (name in listOf("wrong-password", "no-memory")) for (inUse in listOf(true, false)) {
                val what = "$name, ${if (inUse) "in use" else "entered again"}"
                val v = launch("nbk-note-page-asks-password")
                val failed = v.copy(note = s.fixture("nbk-note-page-$name").note.copy(note = v.note.note))
                node(Ids.NBK_NOTE_PASSWORD).settledClick(rule)
                s.awaitKeyboard()
                if (!inUse) {
                    s.show(v.copy(note = s.fixture("nbk-note-page-opening").note.copy(note = v.note.note)))
                    s.hideKeyboard()
                }
                s.show(failed)
                wrong += fieldIsInView("$what, as it comes", failed.note.passwordError)
                if (!inUse) node(Ids.NBK_NOTE_PASSWORD).settledClick(rule)
                s.awaitKeyboard()
                wrong += fieldIsInView("$what, keyboard up", failed.note.passwordError)
                TestEnv.screenshot("nbk-note-page-$name-keyboard-${if (inUse) "in-use" else "entered"}.png")
                typePassword(typed)
                assertEquals(what, typed, inField())
                wrong += fieldIsInView("$what, typed", failed.note.passwordError)
                // The end of the reason, with the keyboard still up.
                fun end() = rule.onNode(reason(failed.note.passwordError), useUnmergedTree = true).fetchSemanticsNode().let { it.positionInRoot.y + it.size.height }
                val page = pageBounds()
                val missing = maxOf(0f, end() - page.bottom)
                rule.onNode(thePage).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, missing) }
                rule.waitForIdle()
                val end = end()
                if (end > page.bottom + 1.5f) wrong += "$what: the reason ends at $end, the page is $page"
            }
        } finally {
            TestEnv.restoreSetting("secure", "show_ime_with_hard_keyboard", before)
        }
        assertEquals(emptyList<String>(), wrong)
    }

    private val isNews = androidx.compose.ui.test.SemanticsMatcher.keyIsDefined(SemanticsProperties.LiveRegion)
    /** Why a try failed, at the field. */
    private fun reason(error: String) = hasText(error) and hasAnyAncestor(hasTestTag(Ids.NBK_PASSWORD_ERROR)) and hasAnyAncestor(hasTestTag(Ids.NBK_NOTE_PASSWORD))
    private val thePage = androidx.compose.ui.test.SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange) and hasAnyDescendant(hasTestTag(Ids.NBK_NOTE_PASSWORD))
    /** In the root, as all that is compared with it: with the keyboard up, Android also moves the whole window. */
    private fun pageBounds() = rule.onNode(thePage).fetchSemanticsNode().boundsInRoot

    /** The field down to where the reason begins, which is a part of its node. */
    private fun fieldIsInView(what: String, error: String): List<String> {
        rule.waitForIdle()
        val page = pageBounds()
        val bar = node(Ids.NBK_OPEN_WITH_PASSWORD).fetchSemanticsNode().positionInRoot.y
        val top = node(Ids.NBK_NOTE_PASSWORD).fetchSemanticsNode().positionInRoot.y
        val why = rule.onNode(reason(error), useUnmergedTree = true).fetchSemanticsNode()
        val begins = why.positionInRoot.y
        val at = "$what: the field is $top to $begins, the reason ends at ${begins + why.size.height}, the page is ${page.top} to ${page.bottom}, the bar begins at $bar"
        android.util.Log.i("NbkNoteScreenTest", at)
        return listOfNotNull(
            at.takeUnless { top >= page.top - 1.5f && begins <= page.bottom + 1.5f && begins <= bar },
            // All of the reason, or the field as high as it goes.
            "more of the reason fits: $at".takeUnless { begins + why.size.height <= page.bottom + 1.5f || top <= page.top + 1.5f },
        )
    }

    /** What the view has is never put into the field, and what was typed is in nothing that Android saves. */
    @Test fun aRotationForgetsThePassword() {
        for (name in listOf("asks-password", "wrong-password", "no-memory")) {
            launch("nbk-note-page-$name")
            assertEquals(name, "", inField())
            typePassword(typed)
            assertEquals("the field takes what is typed", typed, inField())
            // It comes at its own time, and the page brings the field into view then: not after the scroll was read.
            s.hideKeyboard()
            s.scrollToTheEnd()
            val scrolled = rule.onNode(androidx.compose.ui.test.SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange)).fetchSemanticsNode()
                .config[SemanticsProperties.VerticalScrollAxisRange].value().toInt()
            val saved = s.rotate()
            // What is saved is seen here: how far the page was scrolled.
            assertTrue("$name: $scrolled is not in what was saved", scrolled > 0 && "$scrolled" in saved)
            assertFalse("$name: saved", typed in saved || "orange" in saved || "blue kettle" in saved)
            assertEquals(name, "", inField())
        }
        val v = launch("nbk-note-page")
        assertFalse("the text of the note is saved", v.note.note.text in s.rotate())
        assertTrue("it is drawn again", has(v.note.note.text))
    }

    @Test fun aLockLeavingAndTheEndOfThePageTakeThePassword() {
        val asks = hiding(s.fixture("nbk-note-page-asks-password"))
        typePassword(typed)
        // The view that the shell has after a lock.
        val locked = s.fixture("nbk-note-page-closed-again")
        s.show(nbkLockedNotebook(asks.copy(note = locked.note.copy(note = locked.note.note.copy(id = asks.note.note.id)))))
        assertEquals(0, s.count(Ids.NBK_NOTE_PASSWORD))
        s.show(asks.copy(status = NBK_TYPE_AGAIN))
        assertEquals("after the lock", "", inField())
        wants(NBK_TYPE_AGAIN)

        typePassword(typed)
        s.leaveTheApp()
        assertEquals("after leaving the app", "", inField())

        typePassword(typed)
        s.show(asks.copy(leaving = true))
        assertFalse("while the page goes", has(typed))
        assertTrue("still hidden", s.isSecure())
        s.show(asks)
        assertEquals("after leaving the page", "", inField())

        typePassword(typed)
        s.show(asks.page { it.copy(note = it.note.copy(id = "another")) })
        assertEquals("another note", "", inField())
    }

    /** At a lock the text goes, and the one thing to do is to unlock. */
    @Test fun aLock() {
        val v = hiding(s.fixture("nbk-note-page"))
        val text = v.note.note.text
        assertTrue(has(text) && s.isSecure())
        s.show(nbkLockedNotebook(v.copy(note = s.fixture("nbk-note-page-locked").note)))
        assertFalse(has(text))
        assertFalse("nothing to hide", s.isSecure())
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
        // A page that is leaving does not hold on to it either.
        hiding(v)
        s.show(nbkLockedNotebook(v.copy(note = s.fixture("nbk-list").note, leaving = true)))
        assertFalse(has(text))
        // A public note stays; its marks cannot be changed until the unlock.
        val public = nbkLockedNotebook(s.fixture("nbk-note-page-unknown"))
        launch(public)
        assertTrue(has(public.note.note.text))
        assertEquals(0, s.count(Ids.NBK_PICK_SENDER) + s.count(Ids.NBK_ABOUT_SENDER) + s.count(Ids.NBK_ABOUT_SENDER_BUTTON))
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
    }

    /** What the shell says beside the page is there with a button in the bar and without one. */
    @Test fun theStatusIsVisible() {
        for ((name, status) in listOf("nbk-note-page-asks-password" to NBK_TYPE_AGAIN, "nbk-note-page-unknown" to NBK_MARK_NOT_SAVED, "nbk-note-page-look-again" to LONG_STATUS)) {
            launch(s.fixture(name).copy(status = status))
            rule.onNode(tag(Ids.STATUS)).assertIsDisplayed()
            wants(status)
        }
    }

    @Test fun aNoteThatHasToBeLookedAtAgainGoesBack() {
        val v = launch("nbk-note-page-look-again")
        assertEquals(NbkNotePassword.LOOK_AGAIN, v.note.passwordState)
        assertFalse("no block either", has("On Bitcoin"))
        s.tapSending(tag(Ids.NBK_GO_BACK), Action.Ui(UiAction.NavBack))
    }

    /** With no contacts the list of them would be empty, and the shell does not open it. */
    @Test fun withoutContactsNobodyCanBePicked() {
        launch(s.fixture("nbk-note-page-unknown").copy(contacts = s.fixture("nbk-contacts-empty").contacts))
        assertEquals(0, s.count(Ids.NBK_PICK_SENDER))
    }

    /** All of the longest pages can be read: only the bar is pinned. */
    @Test fun theEndCanBeReached() {
        for (name in listOf("nbk-note-page-not-compared", "nbk-note-page-marked-waiting", "nbk-note-page-opened")) {
            val v = launch(name).note
            val last = if (v.passwordState == NbkNotePassword.OPENED) v.passwordText else if (v.note.blockTime != null) "On Bitcoin" else "About the sender"
            s.scrollToTheEnd()
            rule.onNode(hasText(last, substring = true), useUnmergedTree = true).assertIsDisplayed()
        }
        for (name in listOf("nbk-note-page-asks-password", "nbk-note-page-wrong-password", "nbk-note-page-no-memory")) {
            launch(name)
            s.scrollToTheEnd()
            rule.onNode(hasText("On Bitcoin", substring = true), useUnmergedTree = true).assertIsDisplayed()
        }
    }
}
