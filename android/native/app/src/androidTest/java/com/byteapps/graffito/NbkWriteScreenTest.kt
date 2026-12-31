package com.byteapps.graffito

import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import com.byteapps.graffito.ui.OverlaySecurity
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAddressRefused
import uniffi.graffito_shell.NbkAnswer
import uniffi.graffito_shell.NbkAsk
import uniffi.graffito_shell.NbkBringCard
import uniffi.graffito_shell.NbkFeeSpeed
import uniffi.graffito_shell.NbkFields
import uniffi.graffito_shell.NbkNotice
import uniffi.graffito_shell.NbkPasswordCost
import uniffi.graffito_shell.NbkPasswordState
import uniffi.graffito_shell.NbkQuestion
import uniffi.graffito_shell.NbkReaders
import uniffi.graffito_shell.NbkRefused
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.UiAction

// States of the pages of writing that no fixture has: a fixture with named fields changed.

fun nbkNoQuestion() = NbkQuestion(NbkAsk.NOTHING, "", "", emptyList())

fun nbkPasswordDiffers(v: NbkShown) = v.copy(
    write = v.write.copy(
        passwordState = NbkPasswordState.DIFFERS, passwordAgain = RedactedSecret("nine lamps by the harbor"), passwordText = "The two passwords are not the same.",
        canReview = false, refused = NbkRefused.PasswordsDiffer, refusedNotice = NbkNotice("", "Type the same password in both fields.", "", NbkWayOut.NOTHING),
        refusedShort = "Type the same password in both fields.",
    ),
)

fun nbkPasswordEmpty(v: NbkShown) = v.copy(
    write = v.write.copy(
        passwordState = NbkPasswordState.EMPTY, password = RedactedSecret(""), passwordAgain = RedactedSecret(""),
        passwordText = "Type a password. It is an extra lock on a private note: whoever reads it needs the password too.",
        canReview = false, refused = NbkRefused.PasswordEmpty, refusedNotice = NbkNotice("", "Type a password, or turn it off.", "", NbkWayOut.NOTHING),
        refusedShort = "Type a password, or turn it off.",
    ),
)

/** "Review" was tapped, and the shell makes the note. */
fun nbkPreparing(v: NbkShown) = v.copy(write = v.write.copy(canReview = false, reviewButton = "Preparing…"))

/** The review of a note that is sent again, before it is made: the shell has only what it is of. */
fun nbkMaking(v: NbkShown) = v.copy(review = v.review.copy(id = "", canSend = false, sendButton = "", warnings = emptyList()))

/** What the shell has at a lock: the page is empty, and its fields are to be emptied. */
fun nbkCleared(v: NbkShown, locked: NbkShown) = v.copy(write = locked.write, notebook = locked.notebook)

/** "New note" at the largest font: each control sends its action, once, and what is typed is never written over nor kept. */
class NbkWriteScreenTest : NbkLargeFontTest() {
    private fun sends(vararg want: NbkAction, act: () -> Unit) {
        s.clear()
        act()
        rule.waitForIdle()
        assertEquals(want.map { Action.Nbk(it) }, s.actions())
    }

    private fun secret(text: String) = RedactedSecret(text)

    private fun add(tag: String, text: String) = rule.onNodeWithTag(tag).performTextInput(text)

    /** What is in a field, with a password as it is and not as dots. */
    private fun inField(tag: String): String = rule.onNodeWithTag(tag).fetchSemanticsNode().config.let {
        (it.getOrNull(SemanticsProperties.InputText) ?: it[SemanticsProperties.EditableText]).text
    }

    private fun waitDialogs(n: Int) = rule.waitUntil(WAIT_MS) { dialogs() == n }

    @Test fun reviewIsAskedForOnceByADoubleTap() {
        launch("nbk-write")
        rule.onNodeWithTag(Ids.NBK_REVIEW_NOTE).assertIsDisplayed()
        sends(NbkAction.ReviewNote) { rule.onNodeWithTag(Ids.NBK_REVIEW_NOTE).performTouchInput { doubleClick() } }
        assertLastIsFree(hasText("Options"))
        s.tapSending(tag(Ids.NAV_BACK), Action.Ui(UiAction.NavBack))
    }

    @Test fun theTextIsTheUsersOnceTyped() {
        val v = launch("nbk-write")
        val text = v.write.text.reveal()
        assertTrue("opening sends nothing", s.actions().isEmpty())
        assertEquals(text, inField(Ids.NBK_NOTE_TEXT))
        sends(NbkAction.NoteText(secret("$text Bye."))) { add(Ids.NBK_NOTE_TEXT, " Bye.") }
        // A view from before the last letter does not take it back.
        sends { s.show(v.copy(write = v.write.copy(costLine = "Costs about 930 sats"))) }
        assertEquals("$text Bye.", inField(Ids.NBK_NOTE_TEXT))
    }

    @Test fun passwordIsTypedTwice() {
        val v = launch("nbk-write")
        s.tap(tag(Ids.NBK_PASSWORD_ON), NbkAction.PasswordOn(true))
        assertEquals(0, s.count(Ids.NBK_NOTE_PASSWORD))
        s.show(v.copy(write = nbkPasswordEmpty(v).write))
        rule.onNodeWithTag(Ids.NBK_REVIEW_NOTE).assertIsNotEnabled()
        sends(NbkAction.NotePassword(secret("blue door"))) { add(Ids.NBK_NOTE_PASSWORD, "blue door") }
        sends(NbkAction.NotePasswordAgain(secret("blue doo"))) { add(Ids.NBK_NOTE_PASSWORD_AGAIN, "blue doo") }
        val differs = nbkPasswordDiffers(v)
        s.show(differs)
        rule.onNodeWithText(differs.write.passwordText).assertExists()
        rule.onNodeWithText(differs.write.refusedNotice.text).assertIsDisplayed()
        rule.onNodeWithTag(Ids.NBK_REVIEW_NOTE).assertIsNotEnabled()
        // The shell's older password is not taken.
        assertEquals("blue door", inField(Ids.NBK_NOTE_PASSWORD))
        s.tap(tag(Ids.NBK_PASSWORD_ON), NbkAction.PasswordOn(false))
        s.show(v)
        assertEquals(0, s.count(Ids.NBK_NOTE_PASSWORD))
        s.show(v.copy(write = nbkPasswordEmpty(v).write))
        assertEquals("a password that was turned off came back", "", inField(Ids.NBK_NOTE_PASSWORD) + inField(Ids.NBK_NOTE_PASSWORD_AGAIN))
    }

    /**
     * By the pixels of the text: the node of a password field goes on saying dots while the field shows the letters.
     * `nbk-write-password-shown` in the screenshots is the same for the eye.
     */
    @Test fun passwordIsMaskedUntilAsked() {
        launch("nbk-write-password")
        fun drawn(): List<Int> {
            rule.waitForIdle()
            val map = rule.onNodeWithTag(Ids.NBK_NOTE_PASSWORD).captureToImage().toPixelMap()
            // Without the eye at the end, which changes too.
            return (0 until map.height step 2).flatMap { y -> (0 until map.width * 7 / 10 step 2).map { x -> map[x, y].toArgb() } }
        }
        rule.onNodeWithTag(Ids.NBK_NOTE_PASSWORD).performScrollTo()
        val dots = drawn()
        rule.onNode(hasContentDescription("Show password")).settledClick(rule)
        rule.onNode(hasContentDescription("Hide password")).assertExists()
        assertTrue("nothing else is drawn", dots != drawn())
        rule.onNode(hasContentDescription("Hide password")).settledClick(rule)
        assertEquals("masked again", dots, drawn())
    }

    /** A lock, and a sent note: the shell says "clear", and nothing typed is there, also when typing goes on after it. */
    @Test fun aLockEmptiesEveryField() {
        val v = launch("nbk-write-password")
        add(Ids.NBK_NOTE_TEXT, " And more.")
        add(Ids.NBK_NOTE_PASSWORD, "xyz")
        add(Ids.NBK_NOTE_PASSWORD_AGAIN, "xyz")
        val locked = s.fixture("nbk-write-locked")
        s.show(nbkCleared(v, locked))
        rule.onNodeWithText(locked.write.refusedNotice.title).assertExists()
        assertEquals(0, rule.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().size)
        assertEquals("no commit bar on a locked page", 0, s.count(Ids.NBK_REVIEW_NOTE))
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
        val empty = nbkPasswordEmpty(v).write.copy(text = secret(""))
        s.show(v.copy(write = empty))
        assertEquals("", inField(Ids.NBK_NOTE_TEXT) + inField(Ids.NBK_NOTE_PASSWORD) + inField(Ids.NBK_NOTE_PASSWORD_AGAIN))
        assertEquals(NbkFields.CLEAR, locked.write.fields)
    }

    /** A rotation takes the draft from the shell. No text, password or address is in what Android saves. */
    @Test fun aRotationKeepsTheDraftAndSavesNoSecret() {
        val v = launch("nbk-write-password")
        add(Ids.NBK_NOTE_TEXT, " Blue.")
        add(Ids.NBK_NOTE_PASSWORD, "xyz")
        s.press(hasText("To"))
        waitDialogs(1)
        rule.onNode(hasText("Bitcoin address") and hasSetTextAction()).performTextInput("bcrt1qexample")
        val text = secret(v.write.text.reveal() + " Blue.")
        val word = secret(v.write.password.reveal() + "xyz")
        s.show(v.copy(write = v.write.copy(text = text, password = word)))
        s.clear()
        val saved = s.rotate()
        assertTrue("the open sheet and the sats are not in what is saved", "true" in saved && "294" in saved)
        for (one in listOf(v.write.text.reveal(), v.write.password.reveal(), "Blue", "xyz", "bcrt1qexample")) assertFalse("saved: $one", one in saved)
        assertTrue("sent ${s.actions()}", s.actions().isEmpty())
        waitDialogs(1)
        assertEquals("the address is typed again", 0, rule.onAllNodes(hasText("bcrt1qexample", substring = true)).fetchSemanticsNodes().size)
        s.tap(hasText("Done"))
        waitDialogs(0)
        assertEquals(text.reveal(), inField(Ids.NBK_NOTE_TEXT))
        assertEquals(word.reveal(), inField(Ids.NBK_NOTE_PASSWORD))
    }

    @Test fun aLeavingPageDropsThePasswordAndSendsNothing() {
        val v = launch("nbk-write-password")
        add(Ids.NBK_NOTE_PASSWORD, "xyz")
        s.clear()
        s.show(v.copy(leaving = true))
        assertEquals("", inField(Ids.NBK_NOTE_PASSWORD) + inField(Ids.NBK_NOTE_PASSWORD_AGAIN))
        rule.onNodeWithTag(Ids.NBK_REVIEW_NOTE).performTouchInput { doubleClick() }
        rule.onNodeWithTag(Ids.NAV_BACK).settledClick(rule)
        rule.onNodeWithTag(Ids.NBK_PASSWORD_ON).settledClick(rule)
        add(Ids.NBK_NOTE_TEXT, "more")
        assertTrue("${s.actions()}", s.actions().isEmpty())
    }

    @Test fun aNoteToYourselfIsPrivateOrPublic() {
        launch("nbk-write-myself")
        s.tap(tag(Ids.NBK_SET_READERS) and hasText("Public"), NbkAction.SetReaders(NbkReaders.EVERYONE))
        s.tap(tag(Ids.NBK_SET_READERS) and hasText("Private")) // chosen already
        val none = launch("nbk-write-empty")
        s.tap(tag(Ids.NBK_SET_READERS) and hasText("Private"), NbkAction.SetReaders(NbkReaders.MYSELF))
        rule.onNode(tag(Ids.NBK_REFUSED) and hasText(none.write.refusedNotice.text)).assertIsDisplayed()
        rule.onNodeWithTag(Ids.NBK_REVIEW_NOTE).assertIsNotEnabled()
        assertLastIsFree(hasText("Options"))
    }

    /** Public is said over the text, with why, and has no password. */
    @Test fun publicIsSaidClearly() {
        val v = launch("nbk-write-public")
        rule.onNodeWithText(v.write.readersLine, useUnmergedTree = true).assertIsDisplayed()
        rule.onNodeWithText(v.write.readersDetail, useUnmergedTree = true).assertExists()
        assertEquals(0, s.count(Ids.NBK_PASSWORD_ON))
        rule.onNodeWithText("Review public note").assertIsDisplayed()
        assertEquals("nothing would happen yet", 0, s.count(Ids.NBK_ASK_FOR_CARD))
    }

    @Test fun recipientsAreChangedInTheSheet() {
        val v = launch("nbk-write-one-without-card")
        s.press(hasText("To"))
        waitDialogs(1)
        // Of each what the shell says about a private note to them, and who is no contact is not among the contacts.
        for (one in v.write.recipients.filter { it.cardText.isNotEmpty() }) rule.onNode(hasText(one.cardText) and hasAnyAncestor(tag(Ids.nbkTo(one.key))), useUnmergedTree = true).assertExists()
        assertEquals(listOf("", "No contact card · the note would be public", "Ask for their new card · no private note yet"), v.write.recipients.map { it.cardText })
        for (row in v.contacts.rows.filter { it.toLine.isNotEmpty() && s.count(Ids.nbkContact(it.person.contact)) == 1 }) {
            rule.onNode(hasText(row.toLine) and hasAnyAncestor(tag(Ids.nbkContact(row.person.contact))), useUnmergedTree = true).assertExists()
        }
        val (first, second) = v.write.recipients
        s.tap(tagIn(Ids.NBK_REMOVE_RECIPIENT, Ids.nbkTo(second.key)), NbkAction.RemoveRecipient(second.key))
        val sats = tagIn(Ids.NBK_RECIPIENT_SATS, Ids.nbkTo(first.key))
        sends(NbkAction.RecipientSats(first.key, 5_000uL)) { rule.onNode(sats).performTextReplacement("5000") }
        sends { rule.onNode(sats).performTextReplacement("5 sats") }
        sends(NbkAction.RecipientSats(first.key, 0uL)) { rule.onNode(sats).performTextReplacement("") }
        val chosen = v.write.recipients.mapNotNull { it.person?.contact }
        for (gone in chosen) assertEquals("$gone is chosen already", 0, s.count(Ids.nbkContact(gone)))
        val other = v.contacts.rows.first { it.person.contact !in chosen }.person.contact
        s.tap(tagIn(Ids.NBK_ADD_CONTACT, Ids.nbkContact(other)), NbkAction.AddContact(other))
        rule.onNodeWithTag(Ids.NBK_ADD_ADDRESS).assertIsNotEnabled()
        val field = hasText("Bitcoin address") and hasSetTextAction()
        sends { rule.onNode(field).performTextInput(" bcrt1qexample ") }
        s.tap(tag(Ids.NBK_ADD_ADDRESS), NbkAction.AddAddress(secret("bcrt1qexample")))
        // It stays until it was taken, so that it can be put right.
        rule.onNode(field and hasText("bcrt1qexample", substring = true)).assertExists()
        s.tap(tag(Ids.NBK_ADD_ADDRESS), NbkAction.AddAddress(secret("bcrt1qexample")))
        s.show(v.copy(write = v.write.copy(recipients = v.write.recipients + v.write.recipients[1].copy(key = "a9", person = null, line = "bcrt1qex…mple"))))
        assertEquals(0, rule.onAllNodes(field and hasText("bcrt1qexample", substring = true)).fetchSemanticsNodes().size)
        assertLastIsFree(hasText("Done"))
        s.tap(hasText("Done"))
        waitDialogs(0)
    }

    /**
     * What was refused is said at the field, whatever else the page waits for, and what is typed there is the user's: only the address that
     * was taken goes. The refusal goes with the next letter and with the sheet, and comes with the next refusal, also with the same words.
     */
    @Test fun aRefusedAddressStaysToBePutRight() {
        val v = launch("nbk-write-waits")
        s.press(hasText("To"))
        waitDialogs(1)
        val field = hasText("Bitcoin address") and hasSetTextAction()
        val said = "This address cannot be paid. Check it."
        fun says(want: Int, whether: String) = assertEquals(whether, want, rule.onAllNodes(hasText(said), useUnmergedTree = true).fetchSemanticsNodes().size)
        fun refusal(count: UInt, text: String = said) = NbkAddressRefused(count, text)
        rule.onNode(field).performTextInput("bcrt1qexamp")
        s.tap(tag(Ids.NBK_ADD_ADDRESS), NbkAction.AddAddress(secret("bcrt1qexamp")))
        s.show(v.copy(write = v.write.copy(addressRefused = refusal(1u))))
        says(1, "refused")
        // Somebody else comes and goes meanwhile.
        val ana = v.write.recipients.first()
        val other = ana.copy(key = "c9", person = ana.person!!.copy(contact = 9u, name = "Noor"), line = "Noor")
        val more = v.write.copy(recipients = v.write.recipients + other, addressRefused = refusal(1u))
        s.show(v.copy(write = more))
        rule.onNode(field and hasText("bcrt1qexamp")).assertExists()
        s.show(v.copy(write = more.copy(recipients = more.recipients.drop(1))))
        rule.onNode(field and hasText("bcrt1qexamp")).assertExists()
        says(1, "it is about what still stands there")
        rule.onNode(field).performTextInput("l")
        says(0, "another text")
        s.press(tag(Ids.NBK_ADD_ADDRESS))
        s.show(v.copy(write = more.copy(addressRefused = refusal(2u))))
        says(1, "refused again")
        s.tap(hasText("Done"))
        waitDialogs(0)
        s.press(hasText("To"))
        waitDialogs(1)
        says(0, "the sheet was closed")
        rule.onNode(field).performTextInput("bcrt1qexample")
        s.press(tag(Ids.NBK_ADD_ADDRESS))
        s.show(v.copy(write = more.copy(recipients = more.recipients + ana.copy(key = "a9", person = null, line = "bcrt1qex…mple"), addressRefused = refusal(2u, ""))))
        assertEquals("it was taken", 0, rule.onAllNodes(field and hasText("bcrt1qexample")).fetchSemanticsNodes().size)
    }

    /** A key can be pasted into the sheet "To", so its window is hidden from capture over a page that is not, and from autofill. */
    @Test fun theSheetOfRecipientsIsSecret() {
        for ((row, secret) in listOf("To" to true, "Options" to false)) {
            // A page with a private text is secret with all that lies over it, so this is a public one.
            val v = s.fixture("nbk-write-public")
            s.launch(v, overlays = OverlaySecurity(overSecureScreen = false, blockScreenshots = true)) { it.screenWidthDp == 360 }
            s.press(hasText(row))
            waitDialogs(1)
            val root = (rule.onNode(hasText("Done") and hasAnyAncestor(isDialog())).fetchSemanticsNode().root as android.view.View).rootView
            val flags = (root.layoutParams as android.view.WindowManager.LayoutParams).flags
            assertEquals(row, secret, flags and android.view.WindowManager.LayoutParams.FLAG_SECURE != 0)
            assertEquals(row, secret, root.importantForAutofill == android.view.View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS)
        }
    }

    @Test fun theSheetsGoForGood() {
        val v = s.fixture("nbk-write")
        val locked = nbkCleared(v, s.fixture("nbk-write-locked"))
        for (row in listOf("To", "Options")) {
            launch(v)
            s.press(hasText(row))
            waitDialogs(1)
            goesForGood(row, locked, v) { dialogs() == 1 }
        }
    }

    @Test fun options() {
        val v = launch("nbk-write-password")
        s.press(hasText("Options"))
        waitDialogs(1)
        s.tap(tag(Ids.NBK_SET_READERS) and hasText("Public"), NbkAction.SetReaders(NbkReaders.EVERYONE))
        // What each of them is, chosen or not.
        for ((speed, rate) in listOf("Economy" to "1 sat/vB", "Normal" to "2 sat/vB", "Fast" to "4 sat/vB")) {
            assertEquals(speed, 1, rule.onAllNodes(tag(Ids.NBK_FEE_SPEED) and hasText(speed) and hasText(rate)).fetchSemanticsNodes().size)
        }
        s.tap(tag(Ids.NBK_FEE_SPEED) and hasText("Fast"), NbkAction.FeeSpeed(NbkFeeSpeed.FAST))
        s.tap(tag(Ids.NBK_FEE_SPEED) and hasText("Custom"), NbkAction.FeeSpeed(NbkFeeSpeed.CUSTOM))
        val other = NbkPasswordCost.entries.first { it != v.write.passwordCost }
        val label = other.name.lowercase().replaceFirstChar { it.uppercase() }
        s.tap(tag(Ids.NBK_PASSWORD_COST) and hasText(label), NbkAction.PasswordCost(other))
        fun custom(perKvb: ULong) = s.show(v.copy(write = v.write.copy(feeSpeed = NbkFeeSpeed.CUSTOM, costs = v.write.costs.copy(feePerKvb = perKvb))))
        // It says what the shell has until something is typed, and that stays.
        custom(2_000uL)
        custom(7_500uL)
        assertEquals("7.5", inField(Ids.NBK_FEE_RATE))
        sends(NbkAction.FeeRate(3_500uL)) { rule.onNodeWithTag(Ids.NBK_FEE_RATE).performTextReplacement("3,5") }
        custom(9_000uL)
        assertEquals("3,5", inField(Ids.NBK_FEE_RATE))
        // What is no number does not leave the fee of before chosen.
        sends(NbkAction.FeeRate(0uL)) { rule.onNodeWithTag(Ids.NBK_FEE_RATE).performTextReplacement("fast") }
        val low = v.write.copy(
            feeSpeed = NbkFeeSpeed.CUSTOM, canReview = false, refused = NbkRefused.FeeTooLow(1_000uL),
            refusedNotice = NbkNotice("Fee too low", "Choose at least 1 sat/vB.", "", NbkWayOut.NOTHING),
        )
        s.show(v.copy(write = low))
        rule.onNode(hasText("Choose at least 1 sat/vB.") and hasAnyAncestor(tag(Ids.NBK_FEE_RATE)), useUnmergedTree = true).assertExists()
        assertLastIsFree(hasText("Done"))
        s.tap(hasText("Done"))
        waitDialogs(0)
    }

    @Test fun privateNeedsACardOfEveryone() {
        launch("nbk-write-one-without-card")
        s.press(hasText("Options"))
        waitDialogs(1)
        rule.onNode(tag(Ids.NBK_SET_READERS) and hasText("Private")).assertIsNotEnabled()
        rule.onNodeWithText(s.fixture("nbk-write-one-without-card").write.privateOff, useUnmergedTree = true).assertExists()
    }

    @Test fun theContactCardGoesAlongWhenChosen() {
        val v = launch("nbk-write-bring-card")
        s.tap(tag(Ids.NBK_BRING_CARD), NbkAction.BringCard(true))
        val on = launch("nbk-write-bring-card-on")
        val added = (on.write.bringCard as NbkBringCard.Chosen).extra!!
        assertEquals("the costs have it", v.write.costs.fee!! + added, on.write.costs.fee)
        val detail = on.write.costs.lines.first().detail
        rule.onNode(hasText(detail) and hasAnyAncestor(tag(Ids.nbkCostLine(0))), useUnmergedTree = true).assertExists()
        s.tap(tag(Ids.NBK_BRING_CARD), NbkAction.BringCard(false))
        launch("nbk-write")
        assertEquals("not offered", 0, s.count(Ids.NBK_BRING_CARD))
    }

    @Test fun whyNotAndTheWayOut() {
        for ((name, button, action) in listOf(
            Triple("nbk-write-no-bitcoin", Ids.NBK_ADD_BITCOIN, NbkAction.AddBitcoin),
            Triple("nbk-write-waits", Ids.NBK_REFRESH, NbkAction.Refresh),
        )) {
            val v = launch(name)
            rule.onNodeWithText(v.write.refusedNotice.text, useUnmergedTree = true).assertExists()
            rule.onNode(tag(Ids.NBK_REFUSED) and hasText(v.write.refusedShort)).assertIsDisplayed()
            rule.onNodeWithTag(Ids.NBK_REVIEW_NOTE).assertIsNotEnabled()
            s.tap(tag(button), action)
        }
        // As long as a book, with a line for every word too.
        val book = s.fixture("nbk-write-too-long")
        launch(book.copy(write = book.write.copy(text = secret(book.write.text.reveal().replace(' ', '\n')))))
        val v = launch("nbk-write-too-long")
        rule.onNodeWithText(v.write.refusedNotice.text, useUnmergedTree = true).assertExists()
        // What was lost is looked at on the notebook's page.
        s.show(v.copy(write = v.write.copy(refusedNotice = NbkNotice("Something you sent was lost", "Look at it before you send anything else.", "Look at it", NbkWayOut.LOOK_AT_LOST))))
        s.tapSending(tag(Ids.NBK_TOLD_OF_LOST), Action.Ui(UiAction.NavBack))
    }

    /** A reason that can pass leaves the button on. */
    @Test fun aReasonThatCanPassLeavesTheButtonOn() {
        val v = s.fixture("nbk-write-waits")
        launch(v.copy(write = v.write.copy(canReview = true)))
        rule.onNodeWithTag(Ids.NBK_REFUSED).assertIsDisplayed()
        s.tap(tag(Ids.NBK_REVIEW_NOTE), NbkAction.ReviewNote)
    }

    @Test fun whileItIsMadeTheButtonWaits() {
        launch(nbkPreparing(s.fixture("nbk-write-password")))
        rule.onNodeWithText("Preparing…").assertIsDisplayed()
        rule.onNodeWithTag(Ids.NBK_REVIEW_NOTE).assertIsNotEnabled()
        assertTrue(rule.onAllNodes(androidx.compose.ui.test.SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
    }

    @Test fun warningsComeFirst() {
        for (name in listOf("nbk-write-high-fee", "nbk-write-used-before")) {
            val v = launch(name)
            for (warning in v.write.warnings) {
                rule.onNodeWithText(warning.title, useUnmergedTree = true).assertIsDisplayed()
                rule.onNodeWithText(warning.text, useUnmergedTree = true).assertExists()
            }
        }
    }

    /** The warning about the fee opens where the fee is chosen. */
    @Test fun theFeeOfTheWarningCanBeChanged() {
        val v = launch("nbk-write-high-fee")
        rule.onNodeWithText(v.write.warnings.single().button).assertExists()
        s.press(tag(Ids.NBK_CHANGE_FEE))
        waitDialogs(1)
        s.tap(tag(Ids.NBK_FEE_SPEED) and hasText("Normal"), NbkAction.FeeSpeed(NbkFeeSpeed.NORMAL))
        launch("nbk-write-used-before")
        assertEquals("a warning about something else", 0, s.count(Ids.NBK_CHANGE_FEE))
    }

    @Test fun noLongerPrivateHasTwoAnswers() {
        val v = s.fixture("nbk-write-no-longer-private")
        val ask = NbkAsk.NO_LONGER_PRIVATE
        for ((n, answer) in listOf(NbkAnswer.KEEP_PRIVATE, NbkAnswer.MAKE_PUBLIC).withIndex()) {
            launch(v)
            waitDialogs(1)
            assertEquals(2, v.write.question.answers.size)
            assertEquals(answer, v.write.question.answers[n].answer)
            s.tap(tag(Ids.nbkAnswer(n)), NbkAction.Answer("", ask, answer))
        }
        assertLastIsFree(hasText(v.write.question.answers.last().label))
        // Made public already: closing it says nothing more.
        s.clear()
        TestEnv.systemBack()
        rule.waitForIdle()
        assertTrue("${s.actions()}", s.actions().isEmpty())
        launch(v)
        waitDialogs(1)
        sends(NbkAction.Answer("", ask, NbkAnswer.NOT_NOW)) {
            TestEnv.systemBack()
            rule.waitUntil(WAIT_MS) { s.actions().isNotEmpty() }
        }
    }

    /** Asked here, before anything is signed. */
    @Test fun payAgainIsAskedBeforeTheReview() {
        val question = s.fixture("nbk-review-pay-again").review.question
        val v = s.fixture("nbk-write").let { it.copy(write = it.write.copy(canReview = false, question = question)) }
        launch(v)
        rule.onNodeWithText(question.text).assertExists()
        s.tap(tag(Ids.nbkAnswer(1)), NbkAction.Answer("", NbkAsk.PAY_AGAIN, NbkAnswer.PAY_AGAIN))
        launch(v)
        s.tap(tag(Ids.nbkAnswer(0)), NbkAction.Answer("", NbkAsk.PAY_AGAIN, NbkAnswer.NOT_NOW))
    }

    @Test fun manyLongNames() {
        val v = launch("nbk-write-long")
        rule.onNodeWithText(v.write.readersLine, useUnmergedTree = true).assertExists()
        assertLastIsFree(hasText("Options"))
        s.press(hasText("To"))
        waitDialogs(1)
        assertLastIsFree(hasText("Done"))
    }
}
