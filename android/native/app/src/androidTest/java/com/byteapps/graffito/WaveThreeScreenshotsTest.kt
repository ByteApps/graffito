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

// The shell's words (graffito-shell/src/copy.rs), copied for the captures only: no fixture sets them.
private const val KEY_STORAGE_SECURE_CHIP = "This device reports the key is kept in its secure chip."
private const val KEY_WARNING_TITLE = "Key has less protection on this device"
private const val KEY_WARNING_BODY = "This device reports that your key isn't kept in secure hardware. Someone who takes full control of the device could copy the key. " +
    "Reinstalling won't change this, so consider keeping only small amounts in this app."

/**
 * Screenshots of the two Wave 3 screens (settings, contacts) and their choice dialogs and dialogs
 * in light, dark, the largest font scale and dark at the largest scale, from
 * the display with the system's own night mode and font scale (restored
 * afterwards). Views are a fixture's with sample content on top; nothing here
 * is a real address or transaction.
 */
class WaveThreeScreenshotsTest {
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
        val settings = fixture("settings")
        val core = fixture("settings-core-node")
        val electrum = fixture("settings-electrum-node")
        val composeOnly = settings.copy(settings = settings.settings.copy(settingsComposeOnly = true))
        val contacts = fixture("contacts")
        val custom = fixture("settings-custom-node-set")
        val rename = fixture("modal-rename-address")
        // Save with a pasted key the shell refused: its error sits under the field and the dialog stays open.
        val renameInvalid = rename.copy(
            modalsView = rename.modalsView.copy(renamePqInput = "not-a-key", renamePqError = "not a valid quantum public key"),
        )
        // A contact that already has a key: it is shown, with Remove.
        val renameHasKey = rename.copy(ui = rename.ui.copy(renamePqDisplay = "ML-KEM-768 key"))
        val manage = fixture("contacts-manage")
        val empty = fixture("contacts-empty")
        val remove = fixture("modal-confirm-remove-address")
        val newContact = rename.copy(
            ui = rename.ui.copy(pickMode = "manage", renameAddress = "bcrt1p90h6z3p36n9hrzy7580h5l429uwchyg8uc9sz4jwzhdtuhqdl5eqkcyx0f"),
            modalsView = rename.modalsView.copy(renameInput = "", renameSynced = false),
        )
        val toText = { t: String -> { r: ComposeTestRule -> r.onNodeWithText(t).performScrollTo(); Unit } }
        val toTag = { t: String -> { r: ComposeTestRule -> r.onNodeWithTag(t).performScrollTo(); Unit } }
        val open = { title: String -> { r: ComposeTestRule -> r.onNodeWithText(title).performScrollTo().settledClick(r); Unit } }
        return listOf(
            Shot("settings-top", Route.SETTINGS, settings),
            Shot("settings-notes", Route.SETTINGS, settings, toText("Coin selection")),
            // The first row of Notes, with the writing defaults under it.
            Shot("settings-contacts", Route.SETTINGS, settings, toText("New notes")),
            Shot("settings-connection", Route.SETTINGS, settings, toText("Block explorer")),
            Shot("settings-advanced", Route.SETTINGS, settings, toText("Transaction locktime")),
            Shot("settings-bottom", Route.SETTINGS, settings, toTag(Ids.OPEN_RESET_CONFIRM)),
            Shot(
                "settings-key-software", Route.SETTINGS,
                settings.copy(settings = settings.settings.copy(keyProtectionDegraded = true, keyWarningTitle = KEY_WARNING_TITLE, keyWarningBody = KEY_WARNING_BODY)),
                toText(KEY_WARNING_TITLE),
            ),
            Shot("settings-key-storage", Route.SETTINGS, settings.copy(settings = settings.settings.copy(keyStorageLine = KEY_STORAGE_SECURE_CHIP)), toTag(Ids.REVEAL_PRIVATE)),
            // On, as a phone with a screen lock starts out; the fixture says off, and the other shots are of a phone without one.
            Shot("settings-ask-to-unlock", Route.SETTINGS, settings.copy(settings = settings.settings.copy(askToUnlock = true)), toTag(Ids.SET_ASK_TO_UNLOCK)),
            Shot("settings-network-dialog", Route.SETTINGS, settings, open("Network")),
            Shot("settings-node-dialog", Route.SETTINGS, settings, open("Bitcoin node")),
            Shot("settings-fee-dialog", Route.SETTINGS, settings, open("Fee")),
            Shot("settings-coins-dialog", Route.SETTINGS, settings, open("Coin selection")),
            Shot("settings-note-size-dialog", Route.SETTINGS, settings, open("Note size")),
            Shot("settings-info-dialog", Route.SETTINGS, settings) {
                it.onAllNodesWithContentDescription("More about Bitcoin node")[0].performScrollTo().settledClick(it)
            },
            Shot("settings-core-node", Route.SETTINGS, core, toTag(Ids.NODE_ADDRESS_FIELD)),
            Shot("settings-core-credentials", Route.SETTINGS, core, toTag(Ids.SET_NODE_CORE_CREDS)),
            Shot("settings-core-health", Route.SETTINGS, core, toTag(Ids.NODE_HEALTH)),
            Shot("settings-core-unreachable", Route.SETTINGS, fixture("settings-core-unreachable"), toTag(Ids.NODE_HEALTH)),
            Shot("settings-core-rejected", Route.SETTINGS, fixture("settings-core-rejected"), toTag(Ids.NODE_HEALTH)),
            Shot("settings-electrum-node", Route.SETTINGS, electrum, toTag(Ids.NODE_HEALTH)),
            Shot("settings-custom-fee", Route.SETTINGS, electrum, toTag(Ids.SET_COMPOSE_DEFAULT_FEE)),
            Shot("settings-custom-url", Route.SETTINGS, custom, toTag(Ids.SET_NODE_CUSTOM)),
            Shot("settings-gift-low", Route.SETTINGS, custom, toTag(Ids.SET_COMPOSE_DEFAULT_GIFT)),
            Shot("settings-compose-only", Route.SETTINGS, composeOnly),
            Shot("settings-reset-dialog", Route.SETTINGS, fixture("modal-reset-confirm")),
            // An erase whose prompt was not passed: the user is still at the end of the list.
            Shot("settings-erase-not-confirmed", Route.SETTINGS, settings.copy(ui = settings.ui.copy(status = "Not confirmed, so your keys were not removed.")), toTag(Ids.OPEN_RESET_CONFIRM)),
            // The pinned status: the shell's longest fixed sentence whole, and a longer one with the arrow under it.
            Shot("settings-long-status", Route.SETTINGS, settings.copy(ui = settings.ui.copy(status = LONG_STATUS))),
            Shot("settings-status-more", Route.SETTINGS, settings.copy(ui = settings.ui.copy(status = List(8) { LONG_STATUS }.joinToString(" ")))),
            Shot("contacts", Route.CONTACTS, contacts),
            Shot("contacts-empty", Route.CONTACTS, empty),
            Shot("contacts-invalid-address", Route.CONTACTS, fixture("contacts-invalid-address")),
            Shot("contacts-row-menu", Route.CONTACTS, contacts) { it.onAllNodesWithContentDescription("Contact options")[0].performScrollTo().settledClick(it) },
            Shot("contacts-sweep", Route.CONTACTS, fixture("contacts-sweep")),
            Shot("contacts-rename-dialog", Route.CONTACTS, fixture("modal-rename-address")),
            Shot("contacts-rename-invalid-key", Route.CONTACTS, renameInvalid, { r -> r.onNodeWithTag(Ids.SAVE_RENAME).settledClick(r); Unit }),
            Shot("contacts-rename-has-key", Route.CONTACTS, renameHasKey),
            // Opened from Settings: the list to edit it, with nobody in it, and the editor for an address that is not saved.
            Shot("contacts-manage", Route.CONTACTS, manage),
            Shot("contacts-manage-row-menu", Route.CONTACTS, manage) { it.onAllNodesWithContentDescription("Contact options")[0].performScrollTo().settledClick(it) },
            Shot("contacts-manage-remove-dialog", Route.CONTACTS, remove.copy(ui = remove.ui.copy(pickMode = "manage"))),
            Shot("contacts-manage-empty", Route.CONTACTS, empty.copy(ui = empty.ui.copy(pickMode = "manage"))),
            Shot("contacts-new-dialog", Route.CONTACTS, newContact),
            Shot("contacts-new-full", Route.CONTACTS, newContact.copy(modalsView = newContact.modalsView.copy(renamePqInput = "a-key", renamePqError = CONTACTS_FULL))),
            Shot("contacts-remove-dialog", Route.CONTACTS, remove),
        )
    }

    private fun isNight(a: ComponentActivity) =
        (a.resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) ==
            android.content.res.Configuration.UI_MODE_NIGHT_YES

    /** `copy::NODE_FEE_TOO_LOW_SAVED`. */
    private val LONG_STATUS = "Your node turned this note down because the fee is too low. The note is saved. If it has Speed up, use that to raise the fee. If not, write it again with a higher fee."

    /** `copy::CONTACTS_FULL`. */
    private val CONTACTS_FULL = "Your contacts are full: 100 across all networks. Remove one first."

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
                a.setContent { GraffitoTheme { state.value?.let { v -> key(shotNo.intValue) { GraffitoContent(v, {}, secureWindow = noWindow, canAskToUnlock = v.settings.askToUnlock) } } } }
            },
        )
        val dedup = ShotDedup.Pass()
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
            dedup.record(s.name, TestEnv.screenshot("w3-${s.name}-$name.png"))
            if (scale >= 2.0f) overflows += TextOverflowCheck.findOverflows(rule).map { "${s.name}: $it" }
        }
        assertEquals(44, all.size)
        dedup.assertNoDuplicates(name)
        if (overflows.isNotEmpty()) throw AssertionError("Text overflows at the largest font ($name):\n  " + overflows.joinToString("\n  "))
    }

    @Test fun light() = variant("light", night = false, scale = 1.0f)
    @Test fun dark() = variant("dark", night = true, scale = 1.0f)
    @Test fun largestFont() = variant("largest-font", night = false, scale = 2.0f)
    @Test fun darkLargestFont() = variant("dark-largest-font", night = true, scale = 2.0f)
}
