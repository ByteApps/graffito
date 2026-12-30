package com.byteapps.graffito

import android.content.res.Configuration
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

/**
 * Screenshots of every state of the pages of the new notebooks (`nbk-<fixture>-<variant>.png`, `-end` scrolled to the
 * end) and of their sheet, dialogs and menu: light and dark at the device's size, and at 200% font in 360 x 640 dp.
 * At the largest font no text may be cut off, but the previews and the long names that are capped on purpose.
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
        "cards-gone", "missing", "long",
    ).map { "nbk-notebook-$it" } + listOf("used", "used-anyway", "shown-again", "incoming", "none", "locked", "long").map { "nbk-add-bitcoin-$it" }

    /** What is over a page after a tap: the fixture, what to tap, and the name of the shot. */
    private val over = listOf(
        Triple("nbk-notebook-lost", Ids.NBK_TOLD_OF_LOST, "lost-sheet"),
        Triple("nbk-notebook-waiting", Ids.NBK_GIVE_UP, "give-up"),
        Triple("nbk-notebook-missing", Ids.NBK_LET_GO_MISSING, "let-go"),
        Triple("nbk-notebook-waits-cards", Ids.NBK_NAME_CARD, "name-card"),
        Triple("nbk-list", Ids.NBK_CREATE, "create"),
    )

    private fun shoot(name: String) {
        rule.waitForIdle()
        Thread.sleep(400) // a dialog's fade, a ripple
        TestEnv.screenshot("$name.png")
    }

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
        fun check(name: String, cutOnPurpose: String? = null) {
            if (scale < 2f) return
            problems += TextOverflowCheck.findOverflows(rule)
                // A sheet or a page that scrolls has text out of sight; the -end shot shows it.
                .filterNot { "partly out of sight" in it || (cutOnPurpose != null && it.startsWith("\"${cutOnPurpose.take(80)}\"")) }
                .map { "$name: $it" }
        }
        fun state(name: String, body: () -> Unit) {
            runCatching(body).onFailure { problems += "$name: $it" }
        }
        fun end(shot: String) {
            if (small && s.scrollToTheEnd()) shoot("$shot-end")
        }
        for (name in fixtures) state(name) {
            val shown = s.fixture(name)
            s.launch(shown, configured = configured)
            if (name == "nbk-list-archived") s.press(androidx.compose.ui.test.hasText("Archived"))
            shoot("$name-$variant")
            // The one text cut on purpose: a long name in the bar, shown whole under it.
            val cut = if (name == "nbk-notebook-long") shown.notebook.name else null
            check(name, cut)
            end("$name-$variant")
            check(name, cut)
        }
        for ((name, button, shot) in over) state(shot) {
            s.launch(s.fixture(name), configured = configured)
            s.press(androidx.compose.ui.test.hasTestTag(button))
            shoot("nbk-over-$shot-$variant")
            check(shot)
            end("nbk-over-$shot-$variant")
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
