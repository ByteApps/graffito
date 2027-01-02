package com.byteapps.graffito

import androidx.compose.runtime.saveable.SaverScope
import com.byteapps.graffito.ui.screens.nbk.ADD_CONTACT
import com.byteapps.graffito.ui.screens.nbk.MARK_NOT_SAVED
import com.byteapps.graffito.ui.screens.nbk.OfThisProcess
import com.byteapps.graffito.ui.screens.nbk.SAME_KEYS
import com.byteapps.graffito.ui.screens.nbk.answerOfClosing
import com.byteapps.graffito.ui.screens.nbk.cardLine
import com.byteapps.graffito.ui.screens.nbk.dispatchWayOut
import com.byteapps.graffito.ui.screens.nbk.formatBlockTime
import com.byteapps.graffito.ui.screens.nbk.hasASender
import com.byteapps.graffito.ui.screens.nbk.initialOf
import com.byteapps.graffito.ui.screens.nbk.letterOf
import com.byteapps.graffito.ui.screens.nbk.mayStillShow
import com.byteapps.graffito.ui.screens.nbk.isConfirmed
import com.byteapps.graffito.ui.screens.nbk.namedIn
import com.byteapps.graffito.ui.screens.nbk.namesAnotherCard
import com.byteapps.graffito.ui.screens.nbk.notebookIsOpen
import com.byteapps.graffito.ui.screens.nbk.optionsLine
import com.byteapps.graffito.ui.screens.nbk.passwordComesFirst
import com.byteapps.graffito.ui.screens.nbk.rateLine
import com.byteapps.graffito.ui.screens.nbk.rateToType
import com.byteapps.graffito.ui.screens.nbk.rowStatusLine
import com.byteapps.graffito.ui.screens.nbk.satsLine
import com.byteapps.graffito.ui.screens.nbk.sentLabel
import com.byteapps.graffito.ui.screens.nbk.speaksOfSender
import com.byteapps.graffito.ui.screens.nbk.speedLabel
import com.byteapps.graffito.ui.screens.nbk.strengthLabel
import com.byteapps.graffito.ui.screens.nbk.typedRate
import com.byteapps.graffito.ui.screens.nbk.wayOutFromPage
import com.byteapps.graffito.ui.screens.nbk.wayOutToNotebook
import com.byteapps.graffito.ui.screens.nbk.whyStaysLabel
import java.time.ZoneOffset
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAboutSender
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkByYou
import uniffi.graffito_shell.NbkCardAnswer
import uniffi.graffito_shell.NbkCardAnswerButton
import uniffi.graffito_shell.NbkCardAsk
import uniffi.graffito_shell.NbkCardBehind
import uniffi.graffito_shell.NbkCardQuestion
import uniffi.graffito_shell.NbkClosed
import uniffi.graffito_shell.NbkCompared
import uniffi.graffito_shell.NbkFeeSpeed
import uniffi.graffito_shell.NbkFields
import uniffi.graffito_shell.NbkFrom
import uniffi.graffito_shell.NbkKind
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkMark
import uniffi.graffito_shell.NbkMissing
import uniffi.graffito_shell.NbkNew
import uniffi.graffito_shell.NbkNewest
import uniffi.graffito_shell.NbkNotReadable
import uniffi.graffito_shell.NbkNote
import uniffi.graffito_shell.NbkNotePassword
import uniffi.graffito_shell.NbkNoteView
import uniffi.graffito_shell.NbkNotice
import uniffi.graffito_shell.NbkPasswordCost
import uniffi.graffito_shell.NbkPerson
import uniffi.graffito_shell.NbkPlace
import uniffi.graffito_shell.NbkProof
import uniffi.graffito_shell.NbkReaders
import uniffi.graffito_shell.NbkRow
import uniffi.graffito_shell.NbkSenderProof
import uniffi.graffito_shell.NbkSent
import uniffi.graffito_shell.NbkStatus
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.NbkWhyStays
import uniffi.graffito_shell.UiAction

class NbkLogicTest {
    private val dec2026 = 1_798_400_000_000L

    @Test fun theTimeOfABlockInThePhonesZone() {
        assertEquals("Dec 27, 14:05", formatBlockTime(1_798_380_300uL, dec2026, ZoneOffset.UTC, true, Locale.US))
        assertEquals("Dec 27, 3:05 PM", formatBlockTime(1_798_380_300uL, dec2026, ZoneOffset.ofHours(1), false, Locale.US))
    }

    /** An open dialog and its typed name outlive a rotation, not a restart of the app. */
    @Test fun anotherProcessTakesNothingOver() {
        fun <T : Any> through(value: T, otherwise: T, reader: String): T {
            val saved = with(OfThisProcess(otherwise, "one")) { with(SaverScope { true }) { save(value) } }
            return OfThisProcess(otherwise, reader).restore(saved)
        }
        assertEquals(true, through(true, false, "one"))
        assertEquals("Garden", through("Garden", "", "one"))
        assertEquals(false, through(true, false, "two"))
        assertEquals("", through("Garden", "", "two"))
    }

    @Test fun anotherYearIsNamed() {
        assertEquals("Dec 27, 2026, 14:05", formatBlockTime(1_798_380_300uL, dec2026 + 20L * 86_400_000L, ZoneOffset.UTC, true, Locale.US))
    }

    private fun row(status: NbkStatus) = NbkRow(1u, "Garden", null, null, "", NbkNewest.NO_NOTES, "", null, status, "Says so")

    private fun page(status: NbkStatus, notice: NbkNotice) =
        NbkListView(true, status, notice, emptyList(), emptyList(), "", NbkNew.Ready, "")

    private fun notice(way: NbkWayOut) = NbkNotice("Title", "Text", "", way)

    @Test fun aRowDoesNotRepeatTheStatusOfThePage() {
        val locked = NbkStatus.NotReadable(NbkNotReadable.LOCKED)
        assertEquals("", rowStatusLine(row(locked), page(locked, notice(NbkWayOut.UNLOCK))))
        val first = NbkStatus.Searching(first = true, ownNode = false)
        assertEquals("", rowStatusLine(row(NbkStatus.Searching(first = false, ownNode = false)), page(first, notice(NbkWayOut.NOTHING))))
    }

    @Test fun aRowKeepsAStatusOfItsOwn() {
        val opening = NbkStatus.NotReadable(NbkNotReadable.OPENING)
        val locked = NbkStatus.NotReadable(NbkNotReadable.LOCKED)
        assertEquals("Says so", rowStatusLine(row(opening), page(locked, notice(NbkWayOut.UNLOCK))))
        assertEquals("Says so", rowStatusLine(row(NbkStatus.NeedsOwner), page(NbkStatus.UpToDate, NbkNotice("", "", "", NbkWayOut.NOTHING))))
        // Nothing of the page says it.
        assertEquals("Says so", rowStatusLine(row(locked), page(locked, NbkNotice("", "", "", NbkWayOut.NOTHING))))
        // "Look further" is not about the status.
        assertEquals("Says so", rowStatusLine(row(locked), page(locked, notice(NbkWayOut.LOOK_FURTHER))))
    }

    private fun note(id: String, text: String, closed: NbkClosed?) = NbkNote(
        id, NbkFrom.Myself, null, NbkByYou.Nothing, false, "You", "", NbkKind.Private(false), "Private", closed, text, NbkPlace.Waiting, "Waiting", null, false, "",
    )

    private fun notebook(number: UInt, name: String, status: NbkStatus, notes: List<NbkNote>): NbkView {
        val none = NbkNotice("", "", "", NbkWayOut.NOTHING)
        return NbkView(
            number, name, status, none, null, "", false, notes, none, notes.any { it.closed == null }, false, emptyList(), emptyList(), emptyList(),
            emptyList(), "", NbkMissing(emptyList(), emptyList(), "", "", emptyList(), "", "", false), "",
        )
    }

    @Test fun aLeavingPageKeepsItsTextsOnlyWhileTheNotebookIsOpen() {
        val last = notebook(0u, "Diary", NbkStatus.UpToDate, listOf(note("a", "Secret", null), note("b", "Another", null)))
        val closed = listOf(note("a", "Not opened yet.", NbkClosed.NOT_YET), note("b", "Not opened yet.", NbkClosed.NOT_YET))
        fun live(number: UInt = 0u, name: String = "Diary", status: NbkStatus = NbkStatus.UpToDate, notes: List<NbkNote> = closed) =
            notebook(number, name, status, notes)
        assertTrue("left", mayStillShow(last, live()))
        for (status in listOf(NbkStatus.Searching(false, false), NbkStatus.ServerUnreachable(false), NbkStatus.NeedsOwner))
            assertTrue("$status", mayStillShow(last, live(status = status)))
        assertTrue("a note came meanwhile", mayStillShow(last, live(notes = listOf(note("c", "New", null)) + closed)))
        // A lock and the opening after it as one change: nothing was asked since.
        assertFalse("opened again", mayStillShow(last, live(status = NbkStatus.NotAsked)))
        for (why in NbkClosed.entries - NbkClosed.NOT_YET)
            assertFalse("$why", mayStillShow(last, live(notes = listOf(closed[0], note("b", "Closed", why)))))
        assertFalse("open again", mayStillShow(last, live(notes = last.notes)))
        // What was closed before may be closed in any way, and a public note has no lock.
        val some = notebook(0u, "Diary", NbkStatus.UpToDate, listOf(note("a", "Secret", null), note("b", "Password", NbkClosed.PASSWORD_NEEDED), note("c", "Hello", null).copy(kind = NbkKind.Public)))
        assertTrue("only what was open counts", mayStillShow(some, live(notes = listOf(closed[0]) + some.notes.drop(1))))
        val shut = notebook(0u, "Diary", NbkStatus.NotAsked, closed)
        assertTrue("nothing was open", mayStillShow(shut, live(status = NbkStatus.NotAsked)))
        for (why in NbkNotReadable.values()) assertFalse("$why", mayStillShow(last, live(status = NbkStatus.NotReadable(why))))
        // What the shell has without a wallet: its number is the first notebook's, and it is not "locked".
        assertFalse("erased", mayStillShow(last, live(name = "", status = NbkStatus.NotAsked, notes = emptyList())))
        assertFalse("other notes", mayStillShow(last, live(notes = closed.take(1))))
        assertFalse("another notebook", mayStillShow(last, live(number = 1u)))
        assertFalse("another name", mayStillShow(last, live(name = "Family")))
    }

    private val root = generateSequence(java.io.File("").absoluteFile) { it.parentFile }.first { java.io.File(it, "graffito-shell/src").isDirectory }
    private val shellWords = java.io.File(root, "graffito-shell/src/copy/notebooks_write.rs").readText()

    /** The arms `NbkX::Name => "Label"` of the shell, in Kotlin's names. */
    private fun arms(source: String, type: String) = Regex("$type::(\\w+)(?: \\{ \\.\\. \\})? => \"([^\"]*)\"").findAll(source)
        .associate { it.groupValues[1].replace(Regex("(?<=[a-z])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])"), "_").uppercase() to it.groupValues[2] }

    /** The labels that no view has are the shell's own. */
    @Test fun theLabelsAreTheShells() {
        assertEquals(arms(shellWords, "NbkFeeSpeed"), NbkFeeSpeed.entries.associate { it.name to speedLabel(it) })
        assertEquals(arms(shellWords, "NbkPasswordCost"), NbkPasswordCost.entries.associate { it.name to strengthLabel(it) })
        assertEquals(arms(shellWords, "NbkWhyStays"), NbkWhyStays.entries.associate { it.name to whyStaysLabel(it) })
        val sent = java.io.File(root, "graffito-shell/src/copy/notebooks.rs").readText().substringAfter("pub fn sent_line").substringBefore("\n}")
        val shell = arms(sent, "NbkSent")
        for ((name, what) in listOf(
            "PUBLIC" to NbkSent.Public, "TO_CONTACTS" to NbkSent.ToContacts(false), "MYSELF" to NbkSent.Myself(true), "PAYMENT" to NbkSent.Payment, "END" to NbkSent.End,
        )) assertEquals(shell[name], sentLabel(what))
        assertTrue("NbkSent::Card | NbkSent::CardHash => \"${sentLabel(NbkSent.Card)}\"" in sent)
    }

    @Test fun theWordsAboutCardsAreTheShells() {
        val shell = java.io.File(root, "graffito-shell/src/copy/notebooks_cards.rs").readText()
        assertTrue("pub fn same_keys() -> &'static str {\n    \"$SAME_KEYS\"" in shell)
        assertTrue("pub const ADD_CONTACT: &str = \"$ADD_CONTACT\";" in shell)
        val line = shell.substringAfter("pub fn restored_line").substringBefore("\n}")
        assertTrue("format!(\"Card {}, without a name\", u32::from(number) + 1)" in line && "format!(\"Card {}, “{name}”\", u32::from(number) + 1)" in line)
        assertTrue("\"with sender proof\"" in line && "\"without sender proof\"" in line && "format!(\"{named}, {proof}\")" in line)
        assertEquals("Card 1, “Sam”, with sender proof", cardLine(0u, "Sam", true))
        assertEquals("Card 256, without a name, without sender proof", cardLine(255u, "", false))
        assertEquals("A card, “Sam”", cardLine(null, "Sam", null))
    }

    private val ana = NbkPerson(1u, "Ana")
    private fun noteOf(from: NbkFrom, proven: Boolean = false, closed: NbkClosed? = null, kind: NbkKind = NbkKind.Public, detail: String = "") =
        note("a", "Hello", null).copy(from = from, proven = proven, closed = closed, kind = kind, fromDetail = detail)

    /** Nobody who is not proven gets a letter, and only the engine's word on it counts. */
    @Test fun theLetterIsOnlyForAProvenSender() {
        val contact = NbkFrom.Contact(ana, NbkProof.SENDER_PROOF)
        assertEquals("A", letterOf(noteOf(contact, proven = true)))
        for (from in listOf(contact, NbkFrom.SaysItIsFrom(ana), NbkFrom.Unknown, NbkFrom.Myself, NbkFrom.NotOpen(ana))) assertEquals("$from", "", letterOf(noteOf(from)))
        assertEquals("", letterOf(noteOf(NbkFrom.SaysItIsFrom(ana), proven = true)))
    }

    @Test fun onlyTheSenderOfAnOpenNoteOfSomebodyElseIsAskedAbout() {
        assertTrue(hasASender(noteOf(NbkFrom.Unknown)) && hasASender(noteOf(NbkFrom.SaysItIsFrom(ana), kind = NbkKind.Private(true))))
        assertFalse(hasASender(noteOf(NbkFrom.Myself)))
        for (why in NbkClosed.entries) assertFalse("$why", hasASender(noteOf(NbkFrom.Unknown, closed = why)))
    }

    @Test fun whoANoteNames() {
        assertEquals(1u, namedIn(noteOf(NbkFrom.SaysItIsFrom(ana))))
        for (nobody in listOf(NbkFrom.Unknown, NbkFrom.Myself, NbkFrom.NotOpen(ana))) assertEquals("$nobody", null, namedIn(noteOf(nobody)))
    }

    /** What the tests of the page show beside it is what the shell says. */
    @Test fun theStatusOfTheNotePageIsTheShells() {
        val shell = java.io.File(root, "graffito-shell/src/copy/notebooks_cards.rs").readText()
        for (said in listOf("Graffito was locked. Type the password of the note again.", MARK_NOT_SAVED)) assertTrue(said, "\"$said\"" in shell)
        assertTrue("the one with the error icon", "pub const MARK_NOT_SAVED: &str = \"$MARK_NOT_SAVED\";" in shell)
    }

    private fun page(note: NbkNote, compared: NbkCompared = NbkCompared.COMPARED, state: NbkNotePassword = NbkNotePassword.NOT_NEEDED, passwordTitle: String = "") = NbkNoteView(
        0u, "Diary", false, note, compared, "Title", "Text", "", NbkMark.NOTHING, "", false, emptyList(), "", "",
        NbkAboutSender(false, null, "", "", NbkCardBehind.NOT_ASKED, "", "", ""), state, NbkFields.CLEAR, RedactedSecret(""), passwordTitle, "", "", "",
    )

    /** After a lock and for a note that is gone the page says nothing more of the sender, whatever the note still has. */
    @Test fun aLockedOrLostNoteIsNotSpokenOf() {
        for (why in NbkClosed.entries) assertEquals("$why", why != NbkClosed.LOCKED, speaksOfSender(page(noteOf(NbkFrom.NotOpen(null), closed = why, detail = "Not checked yet."))))
        assertTrue(speaksOfSender(page(noteOf(NbkFrom.Unknown))))
        val asks = noteOf(NbkFrom.NotOpen(ana), closed = NbkClosed.PASSWORD_NEEDED)
        for (state in NbkNotePassword.entries) assertEquals("$state", state != NbkNotePassword.LOOK_AGAIN, speaksOfSender(page(asks, state = state)))
    }

    @Test fun thePasswordComesFirstOnlyAtALargeFont() {
        val asks = page(noteOf(NbkFrom.NotOpen(ana), closed = NbkClosed.PASSWORD_NEEDED), passwordTitle = "This note needs a password.")
        assertTrue(passwordComesFirst(asks, 2f) && passwordComesFirst(asks, 1.5f))
        assertFalse(passwordComesFirst(asks, 1f) || passwordComesFirst(asks, 1.3f))
        assertFalse("no field", passwordComesFirst(asks.copy(passwordTitle = ""), 2f))
        assertFalse("open", passwordComesFirst(page(noteOf(NbkFrom.Unknown)), 2f))
    }

    /** Another card is something to know: no triangle, and no check mark either. */
    @Test fun anotherCardIsNoDoubtAndNotConfirmed() {
        for (proof in NbkProof.entries) {
            val note = noteOf(NbkFrom.Contact(ana, proof), proven = true)
            assertEquals("$proof", proof == NbkProof.CHAIN_NAMES_ANOTHER_CARD, namesAnotherCard(note))
            assertEquals("$proof", proof != NbkProof.CHAIN_NAMES_ANOTHER_CARD, isConfirmed(page(note)))
            assertFalse("$proof", isConfirmed(page(note, NbkCompared.NOT_COMPARED)))
        }
        for (from in listOf(NbkFrom.Unknown, NbkFrom.SaysItIsFrom(ana), NbkFrom.NotebookOf(ana))) assertFalse("$from", namesAnotherCard(noteOf(from)))
    }

    /** Closing a question never says what the owner did not tap: "keep it on" would settle the one after a restore. */
    @Test fun closingAQuestionAboutACardChangesNothing() {
        fun question(ask: NbkCardAsk, vararg answers: NbkCardAnswer) = NbkCardQuestion(ask, "", "", emptyList(), answers.map { NbkCardAnswerButton(it, "") })
        val off = arrayOf(NbkCardAnswer.KEEP_ON, NbkCardAnswer.TURN_OFF)
        assertEquals(NbkCardAnswer.NOT_NOW, answerOfClosing(question(NbkCardAsk.GONE_CARDS, NbkCardAnswer.NOT_NOW, NbkCardAnswer.ALL_THE_SAME), NbkSenderProof.ON))
        assertEquals(NbkCardAnswer.NOT_NOW, answerOfClosing(question(NbkCardAsk.FOUND_CARD, NbkCardAnswer.NOT_NOW, NbkCardAnswer.IT_IS_MINE), NbkSenderProof.ON))
        assertEquals(NbkCardAnswer.KEEP_ON, answerOfClosing(question(NbkCardAsk.TURN_OFF_PROOF, *off), NbkSenderProof.ON))
        assertEquals(null, answerOfClosing(question(NbkCardAsk.TURN_OFF_PROOF, *off), NbkSenderProof.ON_ASK_ONCE))
        assertEquals(null, answerOfClosing(question(NbkCardAsk.PROOF_AFTER_RESTORE, *off), NbkSenderProof.ON_ASK_ONCE))
    }

    @Test fun theMarkOfAContactIsItsFirstLetter() {
        assertEquals(listOf("A", "É", "Ñ", "", "7"), listOf("ana", " e\u0301mile", "ñandu", "  ", "7eleven").map { java.text.Normalizer.normalize(initialOf(it), java.text.Normalizer.Form.NFC) })
        assertEquals("\uD83E\uDD8A", initialOf("\uD83E\uDD8A fox"))
    }

    @Test fun aTypedFeeIsNeverLessThanTyped() {
        for ((typed, want) in listOf("1" to 1_000uL, "2.5" to 2_500uL, "2,5" to 2_500uL, " 3 " to 3_000uL, "1.0001" to 1_001uL, ".5" to 500uL, "4." to 4_000uL))
            assertEquals(typed, want, typedRate(typed))
        for (no in listOf("", ".", "-1", "1e3", "2 5", "fast", "1.2.3", "٣")) assertEquals("\"$no\"", 0uL, typedRate(no))
        assertEquals(Long.MAX_VALUE.toULong(), typedRate("999999999999999999"))
        assertEquals(0uL, typedRate("9".repeat(400)))
        for (rate in listOf(1_000uL, 2_500uL, 1_001uL)) assertEquals(rate, typedRate(rateToType(rate)))
        assertEquals("", rateToType(null))
    }

    @Test fun typedSats() {
        assertEquals(0uL, com.byteapps.graffito.ui.screens.nbk.typedSats(""))
        assertEquals(5_000uL, com.byteapps.graffito.ui.screens.nbk.typedSats("5000"))
        assertEquals("too long is refused, not cut", ULong.MAX_VALUE, com.byteapps.graffito.ui.screens.nbk.typedSats("9".repeat(30)))
    }

    @Test fun amountsAreWrittenAsTheShellDoes() {
        assertEquals(listOf("0 sats", "1 sat", "632 sats", "231,500 sats", "1,000,000 sats"), listOf(0uL, 1uL, 632uL, 231_500uL, 1_000_000uL).map(::satsLine))
        assertEquals(listOf("2 sat/vB", "2.5 sat/vB", "2.1 sat/vB", "1,200 sat/vB"), listOf(2_000uL, 2_500uL, 2_001uL, 1_200_000uL).map(::rateLine))
        assertEquals("Private · Normal fee", optionsLine(NbkReaders.MYSELF, NbkFeeSpeed.NORMAL))
        assertEquals("Public · Custom fee", optionsLine(NbkReaders.EVERYONE, NbkFeeSpeed.CUSTOM))
    }

    @Test fun aReviewThatGoesKeepsItsTextOnlyWhileTheNotebookIsOpen() {
        fun live(number: UInt = 0u, name: String = "Diary", status: NbkStatus = NbkStatus.UpToDate) = notebookIsOpen(notebook(number, name, status, emptyList()), 0u, "Diary")
        assertTrue(live())
        assertTrue(live(status = NbkStatus.ServerUnreachable(false)))
        assertFalse("locked and opened again", live(status = NbkStatus.NotAsked))
        for (why in NbkNotReadable.values()) assertFalse("$why", live(status = NbkStatus.NotReadable(why)))
        assertFalse(live(number = 1u))
        assertFalse(live(name = ""))
    }

    @Test fun whatIsOnTheNotebooksPageIsABackFromAPageOverIt() {
        for (way in listOf(NbkWayOut.LOOK_AT_LOST, NbkWayOut.NAME_CARD)) assertEquals(Action.Ui(UiAction.NavBack), wayOutFromPage(way, 0u))
        assertEquals(Action.Nbk(NbkAction.Unlock), wayOutFromPage(NbkWayOut.UNLOCK, 0u))
        assertEquals(null, wayOutFromPage(NbkWayOut.NOTHING, 0u))
        assertEquals(Action.Ui(UiAction.SelectTab(uniffi.graffito_shell.ShellTab.SETTINGS)), wayOutFromPage(NbkWayOut.SETTINGS, 0u))
    }

    /** From the page to record a card, back leads to the own card or its settings, where neither is shown. */
    @Test fun aPageOverAnotherPageOpensTheNotebook() {
        for (way in NbkWayOut.values()) {
            val opens = way == NbkWayOut.LOOK_AT_LOST || way == NbkWayOut.NAME_CARD
            assertEquals("$way", if (opens) Action.Nbk(NbkAction.Open(3u)) else wayOutFromPage(way, 3u), wayOutToNotebook(way, 3u))
        }
    }

    /** DESIGN.md: a dialog's text that is longer than its room shows the arrow. One that scrolls by itself is cut without a sign. */
    @Test fun dialogsOfTheNotebooksScrollWithTheirArrow() {
        val pages = java.io.File(root, "android/native/app/src/main/java/com/byteapps/graffito/ui/screens/nbk").listFiles()!!
        val dialogs = pages.flatMap { page -> page.readText().split("AlertDialog(").drop(1).map { page.name to it.substringBefore("confirmButton") } }
        assertTrue("${dialogs.size}", dialogs.size >= 4)
        for ((name, body) in dialogs) assertTrue(name, "DialogText {" in body && "verticalScroll" !in body)
    }

    /** "Try again" is what the page asked for and did not get; every other way out is the same on each page. */
    @Test fun tryAgainIsWhatThePageAskedFor() {
        for (way in NbkWayOut.values()) {
            val sent = mutableListOf<Action>()
            dispatchWayOut(way, 3u, NbkAction.OwnCard) { sent.add(it) }
            val want = if (way == NbkWayOut.TRY_AGAIN) Action.Nbk(NbkAction.OwnCard) else wayOutFromPage(way, 3u)
            assertEquals("$way", listOfNotNull(want), sent)
        }
    }

    /**
     * A reference to a function inside a page is equal to the one before whatever it holds, so Compose keeps the old one: a
     * page that was leaving still sent. The pages hand on a lambda.
     */
    @Test fun noPageHandsOnAReferenceToItsOwnFunction() {
        val pages = java.io.File(root, "android/native/app/src/main/java/com/byteapps/graffito/ui/screens/nbk").listFiles()!!
        assertTrue(pages.size > 5)
        for (page in pages) {
            val text = page.readText()
            for (own in Regex("(?m)^ +fun (\\w+)\\(").findAll(text)) assertFalse("${page.name}: ::${own.groupValues[1]}", Regex("(?<!\\w)::${own.groupValues[1]}\\b") in text)
        }
    }
}
