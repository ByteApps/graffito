package com.byteapps.graffito

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAddAs
import uniffi.graffito_shell.NbkAddContactView
import uniffi.graffito_shell.NbkContactAnswer
import uniffi.graffito_shell.NbkContactAsk
import uniffi.graffito_shell.NbkFields
import uniffi.graffito_shell.NbkNotice
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.NbkWordsSaid
import uniffi.graffito_shell.UiAction

fun NbkShown.adding(change: (NbkAddContactView) -> NbkAddContactView) = copy(cards = cards.copy(add = change(cards.add)))

/** The contacts, one contact, its words and a card that came in, at the largest font. What is typed or pasted there can be a phrase. */
class NbkContactScreensTest : NbkLargeFontTest() {
    private fun sends(vararg want: NbkAction, act: () -> Unit) {
        s.clear()
        act()
        rule.waitForIdle()
        assertEquals(want.map { Action.Nbk(it) }, s.actions())
    }

    private fun has(text: String) {
        if (text.isNotEmpty()) assertTrue("missing: $text", rule.onAllNodes(hasText(text), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
    }

    private fun node(t: String) = rule.onNodeWithTag(t)
    private fun inField(tag: String): String = node(tag).fetchSemanticsNode().config.let { (it.getOrNull(SemanticsProperties.InputText) ?: it[SemanticsProperties.EditableText]).text }
    private fun systemBack() { TestEnv.systemBack(); rule.waitUntil(WAIT_MS) { s.actions().isNotEmpty() } }

    private fun eightWords(words: List<String>, note: String) {
        assertEquals(8, words.size)
        for ((n, word) in words.withIndex()) rule.onNode(tag(Ids.nbkWord(n + 1)) and hasText("${n + 1}") and hasText(word)).assertExists()
        rule.onNode(tag(Ids.NBK_NOT_A_PHRASE) and hasText(note)).assertExists()
    }

    /** Words of the public test vector: no wallet's. */
    private val phrase = "abandon abandon abandon abandon about"

    @Test fun contacts() {
        val v = launch("nbk-contacts")
        for (row in v.contacts.rows) {
            s.reach(tag(Ids.nbkContact(row.person.contact)))
            has(row.person.name); has(row.line)
            s.tap(tag(Ids.nbkContact(row.person.contact)), NbkAction.OpenContact(row.person.contact))
        }
        s.tap(tag(Ids.NBK_ADD_CONTACT_CARD), NbkAction.AddContactCard(null))
        assertLastIsFree(tag(Ids.nbkContact(v.contacts.rows.last().person.contact)), Ids.NBK_ADD_CONTACT_CARD)
        val none = launch("nbk-contacts-empty")
        has(none.contacts.empty.title); has(none.contacts.empty.text)
        s.tap(tag(Ids.NBK_ADD_CONTACT_CARD), NbkAction.AddContactCard(null))
        // Not known yet is not "no contacts".
        launch(none.copy(contacts = none.contacts.copy(empty = NbkNotice("", "", "", NbkWayOut.NOTHING), addButton = "")))
        rule.onNodeWithText("One moment…").assertExists()
        // Locked: no name, and nothing to add to.
        launch(none.copy(contacts = none.contacts.copy(empty = NbkNotice("Locked", "Unlock to see this.", "Unlock", NbkWayOut.UNLOCK), addButton = "")))
        assertEquals(0, s.count(Ids.NBK_ADD_CONTACT_CARD))
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
        val long = launch("nbk-contacts-long").contacts.rows.last()
        assertLastIsFree(tag(Ids.nbkContact(long.person.contact)), Ids.NBK_ADD_CONTACT_CARD)
        s.tapSending(tag(Ids.NAV_BACK), Action.Ui(UiAction.NavBack))
    }

    @Test fun oneContact() {
        val v = launch("nbk-contact")
        val c = v.cards.contact
        val n = c.person!!.contact
        has(c.person!!.name); has(c.comparedText)
        s.tap(tag(Ids.NBK_COMPARE_WORDS), NbkAction.CompareWords(n))
        launch(v)
        s.tap(tag(Ids.NBK_WRITE_TO), NbkAction.WriteTo(n))
        launch(v)
        assertEquals("nothing to save", 0, s.count(Ids.NBK_SAVE_CONTACT_NAME))
        sends(NbkAction.ContactName(RedactedSecret("Anna"))) { node(Ids.NBK_CONTACT_NAME).performTextReplacement("Anna") }
        s.tap(tag(Ids.NBK_SAVE_CONTACT_NAME), NbkAction.SaveContactName(n))
        assertTrue("no name is saved", "Anna" !in s.rotate())
        launch(v)
        s.tap(tag(Ids.NBK_REMOVE_CONTACT), NbkAction.RemoveContact(n))
        // At this font the second button is the last of the page.
        assertLastIsFree(tag(Ids.NBK_WRITE_TO))
        launch("nbk-contact-compared")
        assertEquals(0, s.count(Ids.NBK_COMPARE_WORDS))
        s.tap(tag(Ids.NBK_WRITE_TO), NbkAction.WriteTo(n))
        launch("nbk-contact-locked")
        assertEquals(0, s.count(Ids.NBK_CONTACT_NAME) + s.count(Ids.NBK_WRITE_TO))
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
    }

    @Test fun whatIsWrongWithACard() {
        for (name in listOf("stopped", "stopped-before", "same-notebook", "broken", "ended", "new-name")) {
            val c = launch("nbk-contact-$name").cards.contact
            for (fact in listOf(c.stoppedNotice.title, c.stoppedNotice.text, c.chainText, c.proposedNameText)) has(fact)
            assertEquals(name, if (c.newCardButton.isEmpty()) 0 else 1, s.count(Ids.NBK_ADD_CONTACT_CARD))
            if (c.newCardButton.isNotEmpty()) s.tap(tag(Ids.NBK_ADD_CONTACT_CARD), NbkAction.AddContactCard(c.person!!.contact))
            // A card that is over has the next one as its button, and why there is none to write.
            assertEquals(name, if (c.writeRefused.isEmpty()) 0 else 1, s.count(Ids.NBK_REFUSED))
            has(c.writeRefused)
            if (c.writeRefused.isNotEmpty()) assertEquals(name, 0, s.count(Ids.NBK_WRITE_TO))
            val last = listOf(Ids.NBK_WRITE_TO, Ids.NBK_COMPARE_WORDS).firstOrNull { c.compareButton.isNotEmpty() && s.count(it) == 1 && (it == Ids.NBK_WRITE_TO || c.writeRefused.isNotEmpty()) }
            assertLastIsFree(tag(last ?: Ids.NBK_REMOVE_CONTACT))
            if (name == "ended") assertEquals("the words of a notebook that has ended", 0, s.count(Ids.NBK_COMPARE_WORDS))
        }
        for (name in listOf("broken", "ended")) assertTrue(name, s.fixture("nbk-contact-$name").cards.contact.writeRefused.isNotEmpty())
    }

    @Test fun removingIsAsked() {
        for ((name, ask) in listOf("remove" to NbkContactAsk.REMOVE, "words-differ" to NbkContactAsk.WORDS_DIFFER)) {
            val v = launch("nbk-contact-$name")
            val n = v.cards.contact.person!!.contact
            has(v.cards.contact.question.text)
            if (ask == NbkContactAsk.WORDS_DIFFER) { assertDialogScrollsWithItsArrow(); launch(v) }
            s.tap(tag(Ids.nbkAnswer(1)), NbkAction.AnswerContact(n, ask, NbkContactAnswer.REMOVE))
            launch(v)
            s.tap(tag(Ids.nbkAnswer(0)), NbkAction.AnswerContact(n, ask, NbkContactAnswer.NOT_NOW))
            launch(v)
            sends(NbkAction.AnswerContact(n, ask, NbkContactAnswer.NOT_NOW)) { systemBack() }
            // Another contact in the question is another answer.
            launch(v)
            s.show(v.copy(cards = v.cards.copy(contact = v.cards.contact.let { it.copy(person = it.person!!.copy(contact = n + 1u, name = "Ben")) })))
            s.tap(tag(Ids.nbkAnswer(1)), NbkAction.AnswerContact(n + 1u, ask, NbkContactAnswer.REMOVE))
        }
    }

    /** The answer is about the card whose words stood there. */
    @Test fun comparing() {
        val v = launch("nbk-compare")
        val c = v.cards.compare
        val n = c.person!!.contact
        has(c.text); has(c.ifDifferent)
        eightWords(c.words.words, c.words.notAPhrase)
        assertLastIsFree(hasText(c.differButton))
        s.tap(hasText(c.matchButton), NbkAction.WordsSaid(n, c.card, NbkWordsSaid.MATCH))
        launch(v)
        s.tap(hasText(c.differButton), NbkAction.WordsSaid(n, c.card, NbkWordsSaid.DIFFER))
        // Another card came while the page stood there: the answer is about the one that is shown now.
        val other = "ab".repeat(32)
        launch(v)
        s.show(v.copy(cards = v.cards.copy(compare = c.copy(card = other, words = c.words.copy(words = c.words.words.reversed())))))
        s.tap(hasText(c.matchButton), NbkAction.WordsSaid(n, other, NbkWordsSaid.MATCH))
        // Seven words are none, and there is nothing to say about them.
        launch(v.copy(cards = v.cards.copy(compare = c.copy(words = c.words.copy(words = c.words.words.drop(1))))))
        assertEquals(0, s.count(Ids.NBK_WORDS_SAID) + s.count(Ids.nbkWord(1)))
        launch("nbk-compare-locked")
        assertEquals(0, s.count(Ids.NBK_WORDS_SAID) + s.count(Ids.nbkWord(1)))
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
    }

    /** What is handed over is gone from the field at once, and nothing goes out before the tap. */
    @Test fun aTypedCardIsHandedOver() {
        launch("nbk-add-contact-paste")
        rule.onNodeWithText("Check card").assertIsNotEnabled()
        rule.onNodeWithText("Paste or type a card first.").assertIsDisplayed()
        sends { node(Ids.NBK_CARD_TEXT).performTextInput("a card") }
        sends(NbkAction.CardText(RedactedSecret("a card"))) { rule.onNodeWithText("Check card").performTouchInput { doubleClick() } }
        assertEquals("", inField(Ids.NBK_CARD_TEXT))
        s.tap(tag(Ids.NBK_CARD_FILE), NbkAction.CardFile)
        s.tapSending(tag(Ids.NAV_BACK), Action.Ui(UiAction.NavBack))
    }

    @Test fun aPastedCardIsNeverInTheField() {
        launch("nbk-add-contact-paste")
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val clipboard = context.getSystemService(ClipboardManager::class.java)
        InstrumentationRegistry.getInstrumentation().runOnMainSync { clipboard.setPrimaryClip(ClipData.newPlainText("", " a pasted card ")) }
        s.tap(hasText("Paste"), NbkAction.CardText(RedactedSecret("a pasted card")))
        assertEquals("", inField(Ids.NBK_CARD_TEXT))
        InstrumentationRegistry.getInstrumentation().runOnMainSync { clipboard.clearPrimaryClip() }
        s.tap(hasText("Paste"))
        has("Nothing to paste. Copy the card first.")
    }

    /** The app is left to copy a card, or for the list of the files: what was typed is gone, and a pasted card or the file comes all the same. */
    @Test fun leavingTheAppTakesWhatWasTyped() {
        val v = launch("nbk-add-contact-paste")
        node(Ids.NBK_CARD_TEXT).performTextInput(phrase)
        assertEquals(phrase, inField(Ids.NBK_CARD_TEXT))
        s.leaveTheApp()
        assertEquals("", inField(Ids.NBK_CARD_TEXT))
        rule.onNodeWithText("Check card").assertIsNotEnabled()
        val clipboard = InstrumentationRegistry.getInstrumentation().targetContext.getSystemService(ClipboardManager::class.java)
        InstrumentationRegistry.getInstrumentation().runOnMainSync { clipboard.setPrimaryClip(ClipData.newPlainText("", "a copied card")) }
        s.tap(hasText("Paste"), NbkAction.CardText(RedactedSecret("a copied card")))
        InstrumentationRegistry.getInstrumentation().runOnMainSync { clipboard.clearPrimaryClip() }
        node(Ids.NBK_CARD_TEXT).performTextInput("half a card")
        s.tap(tag(Ids.NBK_CARD_FILE), NbkAction.CardFile)
        s.leaveTheApp()
        assertEquals("", inField(Ids.NBK_CARD_TEXT))
        val asked = s.fixture("nbk-add-contact")
        s.show(asked)
        for (word in asked.cards.add.words.words) has(word)
        s.show(v)
        assertEquals("", inField(Ids.NBK_CARD_TEXT))
    }

    /** A phrase by mistake: it is not in what Android saves, a lock and a page that leaves take it away, and it does not come back. */
    @Test fun whatIsTypedIsOnlyInMemory() {
        val v = launch("nbk-add-contact-paste")
        node(Ids.NBK_CARD_TEXT).performTextInput(phrase)
        val saved = s.rotate()
        assertFalse("the text is saved", phrase in saved)
        assertEquals("", inField(Ids.NBK_CARD_TEXT))
        val locked = s.fixture("nbk-add-contact-locked")
        for (without in listOf(locked, v.copy(leaving = true))) {
            node(Ids.NBK_CARD_TEXT).performTextInput(phrase)
            s.show(without)
            assertEquals(0, rule.onAllNodes(hasText(phrase, substring = true), useUnmergedTree = true).fetchSemanticsNodes().size)
            s.show(v)
            assertEquals("", inField(Ids.NBK_CARD_TEXT))
        }
        assertEquals(NbkFields.CLEAR, locked.cards.add.fields)
        s.show(locked)
        assertEquals(0, s.count(Ids.NBK_CARD_TEXT))
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
        assertFalse("a view says what is in it", phrase in v.adding { it.copy(cardText = RedactedSecret(phrase)) }.toString())
    }

    /** Whatever it shows, the window is hidden from capture and from autofill. */
    @Test fun thePageIsSecret() {
        for (name in listOf("nbk-add-contact", "nbk-add-contact-paste", "nbk-add-contact-unreadable", "nbk-add-contact-own")) {
            s.launch(s.fixture(name), blocking = true) { it.screenWidthDp == 360 }
            assertTrue(name, s.isSecure())
            val root = (rule.onNodeWithTag(Ids.NAV_BACK).fetchSemanticsNode().root as android.view.View).rootView
            assertEquals(name, android.view.View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS, root.importantForAutofill)
        }
        s.launch(s.fixture("nbk-contact"), blocking = true) { it.screenWidthDp == 360 }
        assertFalse("a contact is not", s.isSecure())
    }

    @Test fun aCardIsAddedWithItsWords() {
        for (name in listOf("", "-same-name", "-next-card", "-next-not-taken", "-no-name", "-long")) {
            val v = launch("nbk-add-contact$name")
            val a = v.cards.add
            for (fact in listOf(a.text, a.whyText, a.wordsTitle, a.wordsText, a.wordsDetail, a.withoutText)) has(fact)
            eightWords(a.words.words, a.words.notAPhrase)
            assertEquals(name, if (a.whose == null) 1 else 0, s.count(Ids.NBK_CONTACT_NAME))
            s.tap(tag(Ids.nbkAdd(0)), NbkAction.AddCard(a.card, NbkAddAs.WORDS_MATCH))
            launch(v)
            s.scrollToTheEnd()
            s.tap(tag(Ids.nbkAdd(1)), NbkAction.AddCard(a.card, NbkAddAs.WITHOUT_COMPARING))
            if (a.leaveButton.isEmpty()) { assertLastIsFree(hasText(a.withoutText)); continue }
            assertLastIsFree(tag(Ids.NBK_GO_BACK))
            s.tapSending(tag(Ids.NBK_GO_BACK), Action.Ui(UiAction.NavBack))
        }
    }

    /** Another card under the finger is another answer, with its own name and not the one that was typed for the first. */
    @Test fun theAnswerIsAboutTheCardThatIsShown() {
        val v = launch("nbk-add-contact")
        val typed = "Ana from work"
        sends(NbkAction.ContactName(RedactedSecret(typed))) { node(Ids.NBK_CONTACT_NAME).performTextReplacement(typed) }
        val other = "ab".repeat(32)
        s.show(v.adding { it.copy(card = other, contactName = RedactedSecret("Rosa")) })
        assertEquals("Rosa", inField(Ids.NBK_CONTACT_NAME))
        s.tap(tag(Ids.nbkAdd(0)), NbkAction.AddCard(other, NbkAddAs.WORDS_MATCH))
        // Without all of its words there is no button to add it.
        launch(v.adding { it.copy(words = it.words.copy(words = it.words.words.drop(1))) })
        assertEquals(0, s.count(Ids.nbkAdd(0)) + s.count(Ids.nbkAdd(1)) + s.count(Ids.nbkWord(1)))
        launch(v)
        s.show(v.copy(leaving = true))
        s.clear()
        node(Ids.nbkAdd(0)).performTouchInput { doubleClick() }
        assertTrue("${s.actions()}", s.actions().isEmpty())
    }

    @Test fun aCardOfAContactLeadsToThem() {
        for (name in listOf("held", "old", "of-contact", "takes", "takes-not-compared")) {
            val a = launch("nbk-add-contact-$name").cards.add
            has(a.title); has(a.text)
            val n = when (val l = a.looked) {
                is uniffi.graffito_shell.NbkLooked.AlreadyHeld -> l.person.contact
                is uniffi.graffito_shell.NbkLooked.OfContact -> l.person.contact
                is uniffi.graffito_shell.NbkLooked.Takes -> l.person.contact
                else -> throw AssertionError(name)
            }
            s.tap(tag(Ids.NBK_OPEN_CONTACT), NbkAction.OpenContact(n))
        }
        has(launch("nbk-add-contact-own").cards.add.title)
        s.tapSending(tag(Ids.NBK_GO_BACK), Action.Ui(UiAction.NavBack))
        has(launch("nbk-add-contact-looking").cards.add.text)
    }

    /** A card that waits stands there by its name, with nothing to give another one until it is dropped. "Check again" gives the same one once more. */
    @Test fun aCardThatWasNotCheckedIsLookedAtAgain() {
        val v = s.fixture("nbk-add-contact-waits")
        launch(v.adding { it.copy(cardText = RedactedSecret("the same card")) })
        has(v.cards.add.notice.title); has(v.cards.add.notice.text)
        s.tap(hasText("Check again"), NbkAction.CardText(RedactedSecret("the same card")))
        assertEquals(0, s.count(Ids.NBK_CARD_TEXT) + s.count(Ids.NBK_CARD_FILE))
        s.tap(hasText("Add another card"), NbkAction.CardText(RedactedSecret("")))
        // One that was behind a note is not in the view: it is checked again from there.
        s.show(v.adding { it.copy(cardText = RedactedSecret(""), leaveButton = "Back to note") })
        assertEquals("a button without an effect", 0, rule.onAllNodes(hasText("Check again")).fetchSemanticsNodes().size)
        s.tapSending(tag(Ids.NBK_GO_BACK) and hasText("Back to note"), Action.Ui(UiAction.NavBack))
        s.tap(hasText("Add another card"), NbkAction.CardText(RedactedSecret("")))
        // Of the others that were not checked, what is typed goes before it.
        val other = uniffi.graffito_shell.NbkLooked.NotAccepted(uniffi.graffito_shell.NbkNotAccepted.Unfinished(uniffi.graffito_shell.NbkUnfinished.NOT_FOUND))
        s.show(v.adding { it.copy(cardText = RedactedSecret("the same card"), looked = other) })
        s.tap(hasText("Check again"), NbkAction.CardText(RedactedSecret("the same card")))
        node(Ids.NBK_CARD_TEXT).performTextInput("another")
        s.tap(hasText("Check card"), NbkAction.CardText(RedactedSecret("another")))
        s.show(v.adding { it.copy(cardText = RedactedSecret(""), looked = other) })
        assertEquals("a button without an effect", 0, rule.onAllNodes(hasText("Check again")).fetchSemanticsNodes().size)
        rule.onNodeWithTag(Ids.NBK_CARD_FILE).assertIsEnabled()
        has(launch("nbk-add-contact-look-again").cards.add.title)
        has(launch("nbk-add-contact-unreadable").cards.add.notice.text)
        assertEquals(1, s.count(Ids.NBK_CARD_TEXT))
        // Without a notebook nothing can be looked at.
        val none = s.fixture("nbk-add-contact-paste")
        launch(none.copy(list = none.list.copy(rows = emptyList(), archived = emptyList())).adding { it.copy(notice = NbkNotice("No notebook yet", "Make a notebook first.", "", NbkWayOut.NOTHING)) })
        assertEquals(0, s.count(Ids.NBK_CARD_TEXT) + s.count(Ids.NBK_CARD_FILE))
        rule.onNodeWithText("No notebook yet").assertIsDisplayed()
        s.tapSending(tag(Ids.NBK_GO_BACK), Action.Ui(UiAction.NavBack))
    }
}
