package com.byteapps.graffito

import android.content.res.Configuration
import android.graphics.Bitmap
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Route

/**
 * Screenshots of every state of the pages of the new notebooks (`nbk-<fixture>-<variant>.png`, `-end` scrolled to the
 * end) and of their sheet, dialogs and menu: light and dark at the device's size, and at 200% font in 360 x 640 dp.
 * At the largest font no text may be cut off, but the previews, the note texts and the long names that are capped on
 * purpose. A `-end` shot is kept only if it shows something else than the shot of the start. The card of what may still
 * be there is longer than that screen, and not the last thing on its page: `-card-end` shows its end.
 */
class NbkScreenshotsTest {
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
    ).map { "nbk-notebook-$it" } + listOf("used", "used-anyway", "shown-again", "incoming", "none", "locked", "long").map { "nbk-add-bitcoin-$it" }

    /** What is over a page after a tap: the fixture, what to tap, and the name of the shot. */
    private val over = listOf(
        Triple("nbk-notebook-lost", Ids.NBK_TOLD_OF_LOST, "lost-sheet"),
        Triple("nbk-notebook-waiting", Ids.NBK_GIVE_UP, "give-up"),
        Triple("nbk-notebook-missing", Ids.NBK_LET_GO_MISSING, "let-go"),
        Triple("nbk-notebook-waits-cards", Ids.NBK_NAME_CARD, "name-card"),
        Triple("nbk-list", Ids.NBK_CREATE, "create"),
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
        Route.NBK_NOTEBOOK -> v.notebook.notes.map { it.text } + v.notebook.name
        else -> emptyList()
    }.filter { it.isNotEmpty() }

    private fun pass(variant: String, night: Boolean, scale: Float, small: Boolean) {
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
        if (small) state("nbk-notebook-missing-unsure card") {
            val name = "nbk-notebook-missing-unsure"
            val shown = s.fixture(name)
            s.launch(shown, configured = configured)
            s.scrollToTheEndOf(androidx.compose.ui.test.hasText(shown.notebook.missing.cards.last().name.ifEmpty { "Contact card" }))
            shoot("$name-$variant-card-end")
            check("$name card", cutOnPurpose(shown))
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

    @Test fun light() = pass("light", night = false, scale = 1.0f, small = false)
    @Test fun dark() = pass("dark", night = true, scale = 1.0f, small = false)
    @Test fun largestFont() = pass("largest-font", night = false, scale = 2.0f, small = true)
}
