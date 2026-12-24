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
import androidx.compose.ui.test.performTextInput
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

    private fun shots(): List<Shot> {
        val notebooks = fixture("notebooks")
        val home = fixture("home")
        val s = home.ui.senders
        // One of three senders hidden: the chip counts the senders still shown.
        val homeFiltered = home.copy(
            ui = home.ui.copy(
                senders = s.mapIndexed { i, x -> if (i == 2) x.copy(excluded = true) else x },
                // The shell's list never holds a hidden sender's notes (locked ones included): filter like it does.
                notes = home.ui.notes.filter { it.senderKey != s[2].key },
            ),
            home = home.home.copy(hiddenSendersLabel = "1 hidden"),
        )
        // The shell's own only-mode and everything-hidden states.
        val homeOnlyContact = fixture("home-only-filter")
        // The same state with the sheet closed: chip, hidden count and the list the shell keeps.
        val homeOnlyClosed = homeOnlyContact.copy(home = homeOnlyContact.home.copy(filterExpanded = false))
        val homeFilteredEmpty = fixture("home-filtered-empty")
        val homeEmpty = home.copy(
            ui = home.ui.copy(notes = emptyList(), senders = emptyList(), watchOnly = false, status = ""),
            home = home.home.copy(needsFunding = true, notesTotal = 0, notesMore = 0, balanceLine = "0 sats"),
        )
        val withoutPending = home.copy(ui = home.ui.copy(notes = home.ui.notes.filter { it.status == uniffi.graffito_shell.NoteStatus.CONFIRMED }))
        val justPublished = withoutPending.copy(home = withoutPending.home.copy(publishedSeq = withoutPending.home.publishedSeq + 1uL))
        val note = fixture("note")
        // The shell's own read-path state fixtures.
        val ownPending = fixture("note-own-pending")
        val sentNote = fixture("note-sent-two-recipients")
        val receivedUnconfirmed = fixture("note-received-unconfirmed")
        val ownConfirmedPrivate = note
        val noteLocked = fixture("note-locked")
        // Time and status states, by changing only those fields of shell fixtures (copy(), no hand-built lists).
        val nowS = System.currentTimeMillis() / 1000
        val startOfToday = java.time.LocalDate.now().atStartOfDay(java.time.ZoneId.systemDefault()).toEpochSecond()
        val tNow = maxOf(nowS - 60, startOfToday + 1)
        val tYesterday = startOfToday - 3_600
        val t3Days = nowS - 3 * 86_400
        val dropped = uniffi.graffito_shell.NoteStatus.DROPPED
        val orphaned = uniffi.graffito_shell.NoteStatus.ORPHANED
        val homeTimes = home.copy(ui = home.ui.copy(notes = home.ui.notes.mapIndexed { i, n ->
            when (i) {
                0 -> n.copy(timeUnix = tNow)
                1 -> n.copy(timeUnix = tYesterday)
                2 -> n.copy(timeUnix = t3Days)
                4 -> n.copy(status = orphaned)
                5 -> n.copy(status = dropped)
                else -> n
            }
        }))
        val activity = fixture("activity")
        val activityTimes = activity.copy(ui = activity.ui.copy(activity = activity.ui.activity.mapIndexed { i, a ->
            when (i) {
                0 -> a.copy(timeUnix = tNow)
                1 -> a.copy(timeUnix = tYesterday)
                2 -> a.copy(timeUnix = t3Days)
                3 -> a.copy(statusKind = orphaned)
                4 -> a.copy(statusKind = dropped)
                else -> a
            }
        }))
        fun noteAt(base: ScreenViews, t: Long, st: uniffi.graffito_shell.NoteStatus? = null) =
            base.copy(note = base.note.copy(noteTimeUnix = t, noteStatus = st ?: base.note.noteStatus))
        val noteToday = noteAt(note, tNow)
        val noteYesterday = noteAt(note, tYesterday)
        val note3Days = noteAt(note, t3Days)
        val noteOrphaned = fixture("note-orphaned")
        val noteDropped = noteAt(noteOrphaned, noteOrphaned.note.noteTimeUnix, dropped)
        val keys = fixture("public-keys")
        val more = { r: ComposeTestRule -> r.onNodeWithContentDescription("More options").settledClick(r); Unit }
        return listOf(
            Shot("notebooks", Route.NOTEBOOKS, notebooks),
            Shot("notebooks-row-menu", Route.NOTEBOOKS, notebooks) { it.onAllNodesWithContentDescription("Notebook options")[1].settledClick(it) },
            Shot("notebooks-archived", Route.NOTEBOOKS, notebooks) { it.onNodeWithText("Archived (1)").performScrollTo().settledClick(it) },
            Shot("nb-rename-dialog", Route.NOTEBOOKS, fixture("modal-nb-rename")),
            Shot("home", Route.HOME, home),
            Shot("home-empty-unfunded", Route.HOME, home.copy(
                ui = home.ui.copy(notes = emptyList(), senders = home.ui.senders.take(1).map { it.copy(excluded = false) }),
                home = home.home.copy(notesTotal = 0, balanceLine = "0 sats · block 214,562"),
            )),
            Shot("home-filtered", Route.HOME, homeFiltered),
            Shot("home-only-contact", Route.HOME, homeOnlyContact),
            Shot("home-only-contact-closed", Route.HOME, homeOnlyClosed),
            Shot("home-filtered-empty", Route.HOME, homeFilteredEmpty),
            Shot("home-empty-needs-funds", Route.HOME, homeEmpty),
            Shot("home-empty-funded", Route.HOME, homeEmpty.copy(home = homeEmpty.home.copy(needsFunding = false))),
            Shot("home-published-snackbar", Route.HOME, withoutPending) { state.value = justPublished },
            Shot("home-from-sheet", Route.HOME, home) { it.onNodeWithText("From").settledClick(it) },
            Shot("home-from-sheet-partial", Route.HOME, homeFiltered) { it.onNodeWithText("From: 2 senders").settledClick(it) },
            Shot("home-receive-sheet", Route.HOME, home) { it.onNodeWithTag(Ids.HOME_ADDRESS).settledClick(it) },
            Shot("home-qr-zoom", Route.HOME, fixture("modal-qr-zoom")),
            Shot("note-confirmed", Route.NOTE, note),
            Shot("note-confirmed-menu", Route.NOTE, note, more),
            Shot("note-pending", Route.NOTE, ownPending),
            Shot("note-pending-menu", Route.NOTE, ownPending, more),
            Shot("note-sent", Route.NOTE, sentNote),
            Shot("note-received-unconfirmed", Route.NOTE, receivedUnconfirmed),
            Shot("note-share-confirm", Route.NOTE, ownConfirmedPrivate) { it.onNodeWithContentDescription("More options").settledClick(it); it.onNodeWithText("Share").settledClick(it); Unit },
            Shot("note-locked", Route.NOTE, noteLocked),
            Shot("note-locked-passphrase-shown", Route.NOTE, noteLocked) {
                it.onNodeWithTag(Ids.NOTE_PASSPHRASE).performTextInput("correct horse")
                it.onNodeWithContentDescription("Show passphrase").settledClick(it); Unit
            },
            Shot("home-time-states", Route.HOME, homeTimes),
            Shot("activity-time-states", Route.ACTIVITY, activityTimes),
            Shot("note-today", Route.NOTE, noteToday),
            Shot("note-yesterday", Route.NOTE, noteYesterday),
            Shot("note-3-days", Route.NOTE, note3Days),
            Shot("note-orphaned", Route.NOTE, noteOrphaned),
            Shot("note-dropped", Route.NOTE, noteDropped),
            Shot("note-dropped-send-again", Route.NOTE, noteDropped.copy(note = noteDropped.note.copy(noteCanResend = true))),
            Shot("activity", Route.ACTIVITY, activity),
            Shot("activity-row-menu", Route.ACTIVITY, activity) { it.onAllNodesWithContentDescription("Transaction options")[0].settledClick(it) },
            Shot("bump-dialog", Route.ACTIVITY, fixture("modal-bump-dialog")),
            Shot("public-keys", Route.PUBLIC_KEYS, keys),
            Shot("public-keys-both-open", Route.PUBLIC_KEYS, keys) { it.onNodeWithText("Descriptor (tr)").performScrollTo().settledClick(it) },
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
        scenario?.close(); scenario = null
        TestEnv.shell("cmd uimode night ${if (night) "yes" else "no"}")
        TestEnv.shell("settings put system font_scale $scale")
        val all = shots()
        state.value = all.first().views
        shotNo.intValue = 0
        scenario = launchComposeAwaiting(
            rule, "$name screenshot pass",
            configApplied = { Math.abs(it.resources.configuration.fontScale - scale) < 0.01f && isNight(it) == night },
            ready = { rule.onAllNodesWithTag(Ids.screen(all.first().route)).fetchSemanticsNodes().size == 1 },
            configTimeoutMs = 10_000, readyTimeoutMs = 10_000,
            content = { a ->
                a.enableEdgeToEdge()
                // key(): each shot starts from fresh composition state (no menu or sheet left open).
                // An UNBOUND SecureWindow: a private note still asks for the flag, nothing is flagged, so the capture shows
                // the screen (the real activity's flag is asserted in ReadPathScreensTest).
                val noWindow = com.byteapps.graffito.ui.SecureWindow()
                a.setContent { GraffitoTheme { state.value?.let { v -> key(shotNo.intValue) { GraffitoContent(v, {}, secureWindow = noWindow) } } } }
            },
        )
        val overflows = ArrayList<String>()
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
            if (scale >= 2.0f) overflows += TextOverflowCheck.findOverflows(rule).map { "${s.name}: $it" }
        }
        assertEquals(40, all.size)
        // Collected over the whole pass so one run names every offender, not only the first.
        if (overflows.isNotEmpty()) throw AssertionError("Text overflows at the largest font ($name):\n  " + overflows.joinToString("\n  "))
    }

    @Test fun light() = variant("light", night = false, scale = 1.0f)
    @Test fun dark() = variant("dark", night = true, scale = 1.0f)
    @Test fun largestFont() = variant("largest-font", night = false, scale = 2.0f)
    @Test fun darkLargestFont() = variant("dark-largest-font", night = true, scale = 2.0f)
}
