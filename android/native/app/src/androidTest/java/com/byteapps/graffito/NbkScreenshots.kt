package com.byteapps.graffito

import android.content.res.Configuration
import android.graphics.Bitmap
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performScrollTo
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import uniffi.graffito_shell.NbkAnswer
import uniffi.graffito_shell.NbkCardBehind
import uniffi.graffito_shell.Route

/**
 * Screenshots of every state of the pages of the new notebooks (`nbk-<fixture>-<variant>.png`, `-end` scrolled to the
 * end) and of their sheet, dialogs and menu: light and dark at the device's size, and at 200% font in 360 x 640 dp.
 * At the largest font no text may be cut off, but the previews, the note texts and the long names that are capped on
 * purpose. A `-end` shot is kept only if it shows something else than the shot of the start. The card of what may still
 * be there is longer than that screen, and not the last thing on its page: `-card-end` shows its end, and `-middle`
 * the part of the page to close a notebook that is in neither. Each pass is a class of its own, so that the emulators
 * of CI can share them: [NbkScreenshotsLightTest], [NbkScreenshotsDarkTest], [NbkScreenshotsLargeFontTest].
 */
abstract class NbkScreenshots {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private val s by lazy { NbkScreen(rule) }
    private val previousNight = TestEnv.nightMode()
    private val previousFontScale = TestEnv.getSetting("system", "font_scale")

    @After fun restore() {
        s.close()
        TestEnv.shell("cmd uimode night $previousNight")
        TestEnv.shell("wm size reset")
        TestEnv.shell("wm density reset")
        TestEnv.restoreSetting("system", "font_scale", previousFontScale)
    }

    private val fixtures = listOf("nbk-list", "nbk-notebook", "nbk-add-bitcoin") + listOf(
        "empty", "searching", "search-stopped", "states", "locked", "two-unused", "making", "archived", "long",
    ).map { "nbk-list-$it" } + listOf(
        "empty", "searching", "search-stopped", "server-searching", "unreachable", "node-too-old", "node-deleted-blocks", "locked", "opening",
        "newer-app", "file-missing", "file-set-aside", "senders", "closed-notes", "waiting", "lost", "waits-search", "waits-cards", "waits-file",
        "cards-gone", "missing", "missing-unsure", "long",
    ).map { "nbk-notebook-$it" } + listOf("used", "used-anyway", "shown-again", "incoming", "none", "locked", "long").map { "nbk-add-bitcoin-$it" } +
        listOf("nbk-write", "nbk-review", "nbk-sent", "nbk-faster", "nbk-notebook-faster") + listOf(
        "empty", "several", "public", "one-without-card", "address", "myself", "password", "password-weak", "bring-card", "bring-card-on", "high-fee", "used-before",
        "too-long", "no-bitcoin", "waits", "locked", "no-longer-private", "long",
    ).map { "nbk-write-$it" } + listOf(
        "first", "public", "public-nobody", "first-public", "myself", "password", "brings-card", "high-fee", "waits-own", "waits-others", "new-chain",
        "pay-again", "locked-until", "send-again", "higher-fee", "stays", "problem", "text-not-shown", "long",
    ).map { "nbk-review-$it" } + listOf("sending", "not-sure", "server-refused").map { "nbk-sent-$it" } +
        listOf("too-low", "in-a-block", "not-the-newest").map { "nbk-faster-$it" } +
        listOf("nbk-own-card", "nbk-record-card", "nbk-card-settings", "nbk-contacts", "nbk-add-contact", "nbk-contact", "nbk-compare", "nbk-compare-locked", "nbk-step-review") +
        listOf("published", "none", "waits", "found", "restored", "record-first", "passed-on", "locked", "long").map { "nbk-own-card-$it" } +
        listOf("first", "again", "gone-cards", "name-too-long", "pay-first", "no-bitcoin", "sats-first", "locked").map { "nbk-record-card-$it" } +
        listOf("off", "turn-off", "after-restore", "without-proof", "sats-first").map { "nbk-card-settings-$it" } + listOf("empty", "long").map { "nbk-contacts-$it" } +
        listOf(
            "paste", "looking", "same-name", "next-card", "next-not-taken", "own", "held", "old", "of-contact", "takes", "takes-not-compared", "look-again",
            "unreadable", "waits", "no-name", "locked", "long",
        ).map { "nbk-add-contact-$it" } +
        listOf("compared", "stopped", "stopped-before", "same-notebook", "broken", "ended", "new-name", "remove", "words-differ", "locked").map { "nbk-contact-$it" } +
        listOf("hash", "asked", "note-and-card", "end", "end-address", "join", "received", "wrong").map { "nbk-step-review-$it" } + "nbk-received-sats" +
        listOf("too-small", "nothing", "more-steps", "wait-for-a-block", "not-asked", "pay-again").map { "nbk-received-sats-$it" } + "nbk-close" +
        listOf("not-chosen", "address", "bad-address", "waiting", "join-first", "wait-for-a-block", "search-first", "locked", "pay-again", "preparing", "join-preparing", "estimating", "only-address", "server-missing", "no-bitcoin", "waits", "nothing-known", "long").map { "nbk-close-$it" } +
        "nbk-bitcoin" + listOf("not-known", "empty", "long", "searching", "first-search", "unreachable", "end-not-seen", "none-found", "more", "not-asked", "locked").map { "nbk-bitcoin-$it" } + NBK_NOTE_PAGES

    /** States of the pages of writing that no fixture has: named fields of one, changed. */
    private val changed: List<Pair<String, () -> NbkShown>> = listOf(
        "nbk-write-password-differs" to { nbkPasswordDiffers(s.fixture("nbk-write-password")) },
        "nbk-write-password-empty" to { nbkPasswordEmpty(s.fixture("nbk-write-password")) },
        "nbk-write-preparing" to { nbkPreparing(s.fixture("nbk-write-password")) },
        "nbk-write-myself-public" to {
            val public = s.fixture("nbk-write-public").write
            s.fixture("nbk-write-myself").let { it.copy(write = it.write.copy(readers = public.readers, readersLine = public.readersLine, reviewButton = public.reviewButton, showsPrivateText = false)) }
        },
        "nbk-write-pay-again" to { s.fixture("nbk-write").let { it.copy(write = it.write.copy(canReview = false, question = s.fixture("nbk-review-pay-again").review.question)) } },
        "nbk-review-pay-again-answered" to { s.fixture("nbk-review-pay-again").let { it.copy(review = it.review.copy(canSend = true, question = nbkNoQuestion())) } },
        "nbk-review-making" to { nbkMaking(s.fixture("nbk-review-send-again")) },
        "nbk-own-card-not-shared" to { s.fixture("nbk-own-card-found").let { it.copy(cards = it.cards.copy(own = it.cards.own.copy(question = nbkNoCardQuestion()))) } },
        "nbk-sent-card" to { nbkCardSent(s.fixture("nbk-sent")) },
        "nbk-note-page-type-again" to { s.fixture("nbk-note-page-asks-password").copy(status = NBK_TYPE_AGAIN) },
        "nbk-note-page-mark-not-saved" to { s.fixture("nbk-note-page-unknown").copy(status = NBK_MARK_NOT_SAVED) },
        "nbk-note-page-public-locked" to { nbkLockedNotebook(s.fixture("nbk-note-page-unknown")) },
        "nbk-note-page-looking" to { s.fixture("nbk-note-page-about-unknown").let { it.copy(note = it.note.copy(about = it.note.about.copy(behind = NbkCardBehind.NOT_ASKED, behindText = "", behindButton = ""))) } },
        "nbk-review-locked" to { s.fixture("nbk-notebook-locked").let { it.copy(route = Route.NBK_REVIEW) } },
    )

    /** What is over a page after a tap: the fixture, what to tap, and the name of the shot. */
    private val over = listOf(
        Triple("nbk-notebook-lost", Ids.NBK_TOLD_OF_LOST, "lost-sheet"),
        Triple("nbk-notebook-waiting", Ids.NBK_GIVE_UP, "give-up"),
        Triple("nbk-notebook-missing", Ids.NBK_LET_GO_MISSING, "let-go"),
        Triple("nbk-notebook-waits-cards", Ids.NBK_NAME_CARD, "name-card"),
        Triple("nbk-list", Ids.NBK_CREATE, "create"),
    )

    /** The sheets of the page of writing: the fixture, the row that opens it, and the name of the shot. */
    private val sheets = listOf(
        Triple("nbk-write-one-without-card", "To", "to"),
        Triple("nbk-write-empty", "To", "to-nobody"),
        Triple("nbk-write-password", "Options", "options"),
        Triple("nbk-write-high-fee", "Options", "options-custom"),
        Triple("nbk-write-public", "Options", "options-no-card"),
    )

    private fun shoot(name: String): Bitmap? {
        rule.waitForIdle()
        Thread.sleep(400) // a dialog's fade, a ripple
        return TestEnv.screenshot("$name.png")
    }

    /** Whether two shots show the same under the status bar, whose clock goes on. */
    private fun alike(a: Bitmap, b: Bitmap): Boolean {
        fun body(bitmap: Bitmap) = Bitmap.createBitmap(bitmap, 0, bitmap.height / 12, bitmap.width, bitmap.height - bitmap.height / 12)
        return body(a).sameAs(body(b))
    }

    /** The texts that are cut short on purpose: a long name in the bar or a row, the preview of a row, the text of a note. */
    private fun cutOnPurpose(v: NbkShown): List<String> = when (v.route) {
        Route.NBK_LIST -> (v.list.rows + v.list.archived).flatMap { listOf(it.name, it.snippet) }
        // A long name in the bar.
        Route.NBK_SENT -> listOf(v.sent.name)
        // Whole at the head of the page then.
        Route.NBK_OWN_CARD -> listOf("My contact card")
        Route.NBK_RECORD_CARD -> listOf(v.cards.record.title, v.cards.record.cardName.reveal())
        Route.NBK_CONTACT -> listOf(v.cards.contact.name.reveal())
        Route.NBK_ADD_CONTACT -> listOf(v.cards.add.contactName.reveal())
        // An open field shows a part of what is in it.
        Route.NBK_WRITE -> listOf(v.write.text.reveal(), v.write.password.reveal())
        Route.NBK_CLOSE -> listOf(v.cards.close.address.reveal())
        Route.NBK_NOTEBOOK -> v.notebook.notes.map { it.text } + v.notebook.name
        else -> emptyList()
    }.filter { it.isNotEmpty() }

    protected fun pass(variant: String, night: Boolean, scale: Float, small: Boolean) {
        TestEnv.shell("cmd uimode night ${if (night) "yes" else "no"}")
        if (small) { TestEnv.shell("wm size 1080x1920"); TestEnv.shell("wm density 480") }
        TestEnv.setFontScale(scale)
        val configured = { it: Configuration ->
            Math.abs(it.fontScale - scale) < 0.01f && ((it.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES) == night &&
                (!small || it.screenWidthDp == 360)
        }
        // Every state is shot and checked before anything fails: one bad state must not cost the others.
        val problems = mutableListOf<String>()
        fun check(name: String, onPurpose: List<String>) {
            if (scale < 2f) return
            problems += TextOverflowCheck.findOverflows(rule)
                // A sheet or a page that scrolls has text out of sight; the -end shot shows it.
                .filterNot { found -> "partly out of sight" in found || onPurpose.any { found.startsWith("\"${it.take(80)}\" (lines=") } }
                .map { "$name: $it" }
        }
        fun state(name: String, body: () -> Unit) {
            runCatching(body).onFailure { problems += "$name: $it" }
        }
        fun end(shot: String, start: Bitmap?) {
            if (!small || !s.scrollToTheEnd()) return
            rule.waitForIdle()
            Thread.sleep(400)
            val end = InstrumentationRegistry.getInstrumentation().uiAutomation.takeScreenshot() ?: return
            if (start == null || !alike(start, end)) TestEnv.saveBitmap("$shot-end.png", end)
        }
        for (name in fixtures) state(name) {
            val shown = s.fixture(name)
            s.launch(shown, configured = configured)
            if (name == "nbk-list-archived") s.press(androidx.compose.ui.test.hasText("Archived"))
            val start = shoot("$name-$variant")
            val cut = cutOnPurpose(shown)
            check(name, cut)
            end("$name-$variant", start)
            check(name, cut)
        }
        for ((name, make) in changed) state(name) {
            val shown = make()
            s.launch(shown, configured = configured)
            val start = shoot("$name-$variant")
            check(name, cutOnPurpose(shown))
            end("$name-$variant", start)
        }
        for ((name, open, shot) in sheets) state(shot) {
            val shown = s.fixture(name)
            s.launch(shown, configured = configured)
            s.press(androidx.compose.ui.test.hasText(open))
            val start = shoot("nbk-over-$shot-$variant")
            check(shot, cutOnPurpose(shown))
            end("nbk-over-$shot-$variant", start)
        }
        state("nbk-write-password-shown") {
            s.launch(s.fixture("nbk-write-password"), configured = configured)
            s.press(androidx.compose.ui.test.hasContentDescription("Show password"))
            shoot("nbk-write-password-shown-$variant")
        }
        for (name in listOf("nbk-review", "nbk-review-locked-until")) state("$name-details") {
            s.launch(s.fixture(name), configured = configured)
            s.press(androidx.compose.ui.test.hasTestTag(Ids.NBK_DETAILS))
            s.scrollToTheEnd()
            shoot("$name-details-$variant")
            check("$name-details", emptyList())
        }
        if (small) state("nbk-notebook-missing-unsure card") {
            val name = "nbk-notebook-missing-unsure"
            val shown = s.fixture(name)
            s.launch(shown, configured = configured)
            s.scrollToTheEndOf(androidx.compose.ui.test.hasText(shown.notebook.missing.cards.last().name.ifEmpty { "Contact card" }))
            shoot("$name-$variant-card-end")
            check("$name card", cutOnPurpose(shown))
        }
        // The middle of the page to close a notebook is in no shot of its start or its end.
        if (small) for (name in listOf("nbk-close", "nbk-close-address", "nbk-close-bad-address", "nbk-close-waiting")) state("$name middle") {
            val shown = s.fixture(name)
            s.launch(shown, configured = configured)
            if (s.count(Ids.NBK_CLOSE_ADDRESS) > 0) {
                rule.onNodeWithTag(Ids.NBK_CLOSE_ADDRESS).performScrollTo()
                shoot("$name-$variant-middle-address")
            }
            rule.onNodeWithTag(Ids.NBK_COST).performScrollTo()
            shoot("$name-$variant-middle")
            // The card can be higher than the window: its last line, and what stands under it.
            rule.onNodeWithTag(Ids.nbkCostLine(shown.cards.close.lines.lastIndex)).performScrollTo()
            shoot("$name-$variant-middle-sum")
            if (shown.cards.close.waitingText.isNotEmpty()) {
                rule.onNode(androidx.compose.ui.test.hasText(shown.cards.close.waitingText)).performScrollTo()
                shoot("$name-$variant-middle-waiting")
            }
            check("$name middle", cutOnPurpose(shown))
        }
        // What goes on is off for a moment when the question comes up.
        state("nbk-close-pay-again-ready") {
            val shown = s.fixture("nbk-close-pay-again")
            s.launch(shown, configured = configured)
            val goesOn = Ids.nbkAnswer(shown.cards.close.payAgain.answers.indexOfFirst { it.answer == NbkAnswer.PAY_AGAIN })
            rule.waitUntil(WAIT_MS) { rule.onAllNodes(hasTestTag(goesOn) and isEnabled()).fetchSemanticsNodes().size == 1 }
            shoot("nbk-close-pay-again-ready-$variant")
        }
        for (name in listOf("nbk-list", "nbk-list-empty")) state("$name-status") {
            val shown = s.fixture(name).copy(status = LONG_STATUS)
            s.launch(shown, configured = configured)
            val start = shoot("$name-status-$variant")
            val cut = cutOnPurpose(shown)
            check("$name-status", cut)
            end("$name-status-$variant", start)
        }
        state("nbk-list-status-notice") {
            val shown = s.fixture("nbk-list-search-stopped").copy(status = LONG_STATUS)
            assertEquals("The search stopped", shown.list.notice.title)
            s.launch(shown, configured = configured)
            val start = shoot("nbk-list-status-notice-$variant")
            check("nbk-list-status-notice", cutOnPurpose(shown))
            end("nbk-list-status-notice-$variant", start)
        }
        for ((name, button, shot) in over) state(shot) {
            val shown = s.fixture(name)
            s.launch(shown, configured = configured)
            s.press(androidx.compose.ui.test.hasTestTag(button))
            val start = shoot("nbk-over-$shot-$variant")
            check(shot, cutOnPurpose(shown))
            end("nbk-over-$shot-$variant", start)
        }
        state("menu") {
            s.launch(s.fixture("nbk-notebook"), configured = configured)
            s.press(hasContentDescription("Notebook options"))
            shoot("nbk-over-menu-$variant")
        }
        assertEquals(emptyList<String>(), problems)
    }
}
