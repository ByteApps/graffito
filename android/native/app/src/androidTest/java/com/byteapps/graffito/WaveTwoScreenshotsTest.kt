package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.Route

/**
 * Screenshots of the five Wave 2 screens and their sheets, menus and dialogs
 * in light, dark, the largest font scale and dark at the largest scale, from
 * the display with the system's own night mode and font scale (restored
 * afterwards). Views are a fixture's with sample content on top; nothing here
 * is a real address or transaction.
 */
class WaveTwoScreenshotsTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<ComponentActivity>? = null
    private val state = mutableStateOf<ScreenViews?>(null)
    private val shotNo = mutableIntStateOf(0)
    private var previousNight: String? = null
    private var previousFontScale: String? = null
    private var saved = false

    @After fun restore() {
        scenario?.close()
        if (!saved) return
        previousNight?.let { TestEnv.shell("cmd uimode night $it") }
        TestEnv.restoreSetting("system", "font_scale", previousFontScale)
    }

    private fun fixture(name: String): ScreenViews = GraffitoApp.newFixture(name).let { ScreenViews.of(it).also { _ -> it.close() } }

    private class Shot(val name: String, val route: Route, val views: ScreenViews, val act: (ComposeTestRule) -> Unit = {})

    /** The note screen for row [row] of the home fixture's list, written in the shell's detail format. */
    private fun noteOf(row: Int, kind: String, height: String, from: String? = null, to: String? = null, pending: Boolean = false, badge: String? = null): ScreenViews {
        val home = fixture("home")
        val v = fixture("note")
        val n = home.ui.notes[row]
        val body = n.title
        val detail = "$body\n\nid: ${n.id.take(8)}…\nkind: $kind\ntxids: ${n.id}\nheight: $height\n" +
            (from?.let { "from: $it\n" } ?: "") + (to?.let { "to: $it\n" } ?: "")
        val notes = home.ui.notes.mapIndexed { i, x -> if (i == row && badge != null) x.copy(badge = badge) else x }
        return v.copy(
            ui = v.ui.copy(noteViewId = n.id, notes = notes, senders = home.ui.senders),
            note = v.note.copy(noteDetail = detail, notePending = pending, noteTxid = n.id),
        )
    }

    private fun shots(): List<Shot> {
        val notebooks = fixture("notebooks")
        val home = fixture("home")
        val s = home.ui.senders
        // One of three senders hidden: the chip counts the senders still shown.
        val homeFiltered = home.copy(
            ui = home.ui.copy(senders = s.mapIndexed { i, x -> if (i == 2) x.copy(excluded = true) else x }),
            home = home.home.copy(hiddenSendersLabel = "1 hidden"),
        )
        val homeOnlyContact = home.copy(
            ui = home.ui.copy(senders = s.mapIndexed { i, x -> if (i != 1) x.copy(excluded = true) else x }, notes = home.ui.notes.filterIndexed { i, _ -> i == 2 || i == 3 }),
            home = home.home.copy(hiddenSendersLabel = "2 hidden"),
        )
        // Everything filtered out: the list says so and offers Show all.
        val homeFilteredEmpty = home.copy(
            ui = home.ui.copy(senders = s.map { it.copy(excluded = true) }, notes = emptyList()),
            home = home.home.copy(hiddenSendersLabel = "3 hidden", notesTotal = 0),
        )
        val withoutPending = home.copy(ui = home.ui.copy(notes = home.ui.notes.filter { it.badge == "confirmed" }))
        val justPublished = home.copy(ui = home.ui.copy(notes = listOf(home.ui.notes[0]) + withoutPending.ui.notes))
        val note = fixture("note")
        val ownPending = noteOf(0, "own · public", "unconfirmed", pending = true)
        val sentNote = noteOf(1, "own · directed · private", "unconfirmed", to = s[1].key, pending = true)
        val receivedUnconfirmed = noteOf(2, "received · directed · private", "unconfirmed", from = s[1].key, to = s[0].key, badge = "pending")
        val ownConfirmedPrivate = noteOf(6, "own · private", "214402")
        val noteLocked = note.copy(
            ui = note.ui.copy(noteLocked = true, noteUnlockCaption = "This note is locked. Enter its passphrase to view it."),
            note = note.note.copy(noteUnlockNeedsPassword = true, noteDetail = "(locked — see below to unlock)\n\nid: 3f9a1c20…\nkind: received · directed · private\ntxids: x\nheight: 214511\nfrom: ${s[1].key}\n"),
        )
        val activity = fixture("activity")
        val keys = fixture("public-keys")
        val more = { r: ComposeTestRule -> r.onNodeWithContentDescription("More options").performClick(); Unit }
        return listOf(
            Shot("notebooks", Route.NOTEBOOKS, notebooks),
            Shot("notebooks-row-menu", Route.NOTEBOOKS, notebooks) { it.onAllNodesWithContentDescription("Notebook options")[1].performClick() },
            Shot("notebooks-archived", Route.NOTEBOOKS, notebooks) { it.onNodeWithText("Archived (1)").performScrollTo().performClick() },
            Shot("nb-rename-dialog", Route.NOTEBOOKS, fixture("modal-nb-rename")),
            Shot("home", Route.HOME, home),
            Shot("home-filtered", Route.HOME, homeFiltered),
            Shot("home-only-contact", Route.HOME, homeOnlyContact),
            Shot("home-filtered-empty", Route.HOME, homeFilteredEmpty),
            Shot("home-published-snackbar", Route.HOME, withoutPending) { state.value = justPublished },
            Shot("home-from-sheet", Route.HOME, home) { it.onNodeWithText("From").performClick() },
            Shot("home-from-sheet-partial", Route.HOME, homeFiltered) { it.onNodeWithText("From: 2 senders").performClick() },
            Shot("home-receive-sheet", Route.HOME, home) { it.onNodeWithTag(Ids.HOME_ADDRESS).performClick() },
            Shot("home-qr-zoom", Route.HOME, fixture("modal-qr-zoom")),
            Shot("note-confirmed", Route.NOTE, note),
            Shot("note-confirmed-menu", Route.NOTE, note, more),
            Shot("note-pending", Route.NOTE, ownPending),
            Shot("note-pending-menu", Route.NOTE, ownPending, more),
            Shot("note-sent", Route.NOTE, sentNote),
            Shot("note-received-unconfirmed", Route.NOTE, receivedUnconfirmed),
            Shot("note-share-confirm", Route.NOTE, ownConfirmedPrivate) { it.onNodeWithContentDescription("More options").performClick(); it.onNodeWithText("Share").performClick(); Unit },
            Shot("note-locked", Route.NOTE, noteLocked),
            Shot("activity", Route.ACTIVITY, activity),
            Shot("activity-row-menu", Route.ACTIVITY, activity) { it.onAllNodesWithContentDescription("Transaction options")[0].performClick() },
            Shot("bump-dialog", Route.ACTIVITY, fixture("modal-bump-dialog")),
            Shot("public-keys", Route.PUBLIC_KEYS, keys),
            Shot("public-keys-both-open", Route.PUBLIC_KEYS, keys) { it.onNodeWithText("Descriptor (tr)").performScrollTo().performClick() },
            Shot("public-keys-qr-zoom", Route.PUBLIC_KEYS, keys.copy(modals = listOf(Modal.QR_ZOOM))),
        )
    }

    private fun isNight(a: ComponentActivity) =
        (a.resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) ==
            android.content.res.Configuration.UI_MODE_NIGHT_YES

    private fun variant(name: String, night: Boolean, scale: Float) {
        if (!saved) {
            previousNight = TestEnv.nightMode()
            previousFontScale = TestEnv.getSetting("system", "font_scale")
            TestEnv.record("pre night=$previousNight font_scale=$previousFontScale")
            saved = true
        }
        scenario?.close()
        TestEnv.shell("cmd uimode night ${if (night) "yes" else "no"}")
        TestEnv.shell("settings put system font_scale $scale")
        val all = shots()
        state.value = all.first().views
        shotNo.intValue = 0
        scenario = ActivityScenario.launch(ComponentActivity::class.java)
        scenario!!.onActivity { a ->
            a.enableEdgeToEdge()
            // key(): each shot starts from fresh composition state (no menu or sheet left open).
            a.setContent { GraffitoTheme { state.value?.let { v -> key(shotNo.intValue) { GraffitoContent(v, {}) } } } }
        }
        rule.waitUntil(10_000) {
            var ok = false
            scenario!!.onActivity { ok = Math.abs(it.resources.configuration.fontScale - scale) < 0.01f && isNight(it) == night }
            ok
        }
        for ((i, s) in all.withIndex()) {
            state.value = s.views
            shotNo.intValue = i
            rule.waitUntil(5_000) { rule.onAllNodesWithTag(Ids.screen(s.route)).fetchSemanticsNodes().size == 1 }
            rule.waitForIdle()
            Thread.sleep(if (i == 0) 1800L else 700L)
            s.act(rule)
            rule.waitForIdle()
            // Sheets and dialogs animate in; menus pop.
            Thread.sleep(1000L)
            TestEnv.screenshot("w2-${s.name}-$name.png")
        }
        assertEquals(27, all.size)
    }

    @Test fun light() = variant("light", night = false, scale = 1.0f)
    @Test fun dark() = variant("dark", night = true, scale = 1.0f)
    @Test fun largestFont() = variant("largest-font", night = false, scale = 2.0f)
    @Test fun darkLargestFont() = variant("dark-largest-font", night = true, scale = 2.0f)
}
