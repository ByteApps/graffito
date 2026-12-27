package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.LocalInputApplied
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.screens.RenameContactDialog
import com.byteapps.graffito.ui.screens.SettingsScreen
import uniffi.graffito_ffi.GraffitoApp
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.LocalSaveableStateRegistry
import androidx.compose.runtime.saveable.SaveableStateRegistry
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.filterToOne
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ContactsAction
import uniffi.graffito_shell.ModalsAction
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.SettingsAction
import uniffi.graffito_shell.SettingsView
import uniffi.graffito_shell.ShellTab
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.ViewInput

/**
 * The two Wave 3 screens (settings, contacts) and the dialogs they open, in the real activity on their
 * bridge fixtures: each renders its fixture, every row sends the shell's own action (`dispatched()` is
 * compared whole), text fields send the expected `ViewInput`, and back sends `NavBack`. The Core RPC
 * password is checked here for masking and autofill exclusion; the end-to-end gate (a node, credentials,
 * health) is [WaveThreeRealModeTest].
 */
class WaveThreeScreensTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel

    @After fun tearDown() { scenario?.close(); direct?.close() }

    private fun launch(fixture: String, route: Route? = null) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s ->  // bare-launch-ok: waits on model.ready, not a tag
            s.onActivity { model = it.model }
        }
        rule.waitUntil(10_000) { model.ready.value }
        if (route != null) rule.onNodeWithTag(Ids.screen(route)).assertIsDisplayed()
        model.app.clearDispatched()
        model.app.clearInputs()
    }

    private fun waitDispatched(want: List<Action>) {
        try { rule.waitUntil(WAIT_MS) { model.app.dispatched() == want } } catch (e: Throwable) { /* the assert below says what differs */ }
        assertEquals(want, model.app.dispatched())
        model.app.clearDispatched()
    }

    private fun waitInputs(want: List<ViewInput>) {
        try { rule.waitUntil(WAIT_MS) { model.app.inputs() == want } } catch (e: Throwable) { }
        assertEquals(want, model.app.inputs())
        model.app.clearInputs()
    }

    private fun tap(tag: String) {
        val n = rule.onNodeWithTag(tag)
        try { n.performScrollTo() } catch (e: AssertionError) { /* a fixed part of the screen */ }
        n.settledClick(rule)
    }

    private fun tapText(text: String) {
        val n = rule.onNodeWithText(text)
        try { n.performScrollTo() } catch (e: AssertionError) { }
        n.settledClick(rule)
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size
    private fun onText(t: String) = rule.onAllNodesWithText(t).fetchSemanticsNodes().size

    /** Open the row titled [title] (a choice dialog) and pick [option]. */
    private fun choose(title: String, option: String, tag: String) {
        tapText(title)
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(hasTestTag(tag) and hasText(option)).fetchSemanticsNodes().isNotEmpty() }
        rule.onNode(hasTestTag(tag) and hasText(option)).settledClick(rule)
    }

    private fun textOf(tag: String): String = rule.onNodeWithTag(tag, useUnmergedTree = true).fetchSemanticsNode().config
        .getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""

    private fun editable(tag: String): String =
        rule.onNodeWithTag(tag).fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text ?: error("$tag has no editable text")

    // ---- settings ------------------------------------------------------------------------------

    @Test fun settingsIsASectionedListWithEveryRowDispatching() {
        launch("settings", Route.SETTINGS)
        assertEquals("a tab root: no back control", 0, count(Ids.NAV_BACK))
        for (h in listOf("Key and account", "Notes", "Connection", "Advanced", "General")) rule.onNode(hasText(h) and SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading)).performScrollTo().assertIsDisplayed()
        // Apple-only and Wallet-tab cards are not here.
        assertEquals(0, onText("iCloud backup"))
        assertEquals(0, onText("Sweep wallet"))
        assertEquals(0, onText("Separate spending wallet"))
        assertEquals("regtest", textOf(Ids.SETTINGS_NETWORK))

        // Key and account.
        rule.onNodeWithText("Recovery phrase · regtest · 2 notebooks").performScrollTo().assertIsDisplayed()
        tap(Ids.OPEN_ACCOUNT_PICKER)
        tap(Ids.REVEAL_PUBLIC)
        tap(Ids.REVEAL_PRIVATE)
        rule.onNodeWithText("Lets others send you notes with quantum protection").assertExists()
        rule.onNodeWithText("Protects a note to someone who has a quantum key against future quantum computers.").assertExists()
        assertEquals(0, rule.onAllNodesWithText("post-quantum", substring = true, ignoreCase = true).fetchSemanticsNodes().size)
        tap(Ids.OPEN_PQ_KEYS)
        rule.onNodeWithTag(Ids.OPEN_CONTACTS).performScrollTo().assertTextEquals("Contacts", "The people you write to").assertHeightIsAtLeast(48.dp)
        tap(Ids.OPEN_CONTACTS)
        tap(Ids.OPEN_RESET_CONFIRM)
        waitDispatched(listOf(
            Action.Settings(SettingsAction.OpenAccountPicker),
            Action.Settings(SettingsAction.RevealPublic),
            Action.Settings(SettingsAction.RevealPrivate),
            Action.Settings(SettingsAction.OpenPqKeys),
            Action.Settings(SettingsAction.OpenContacts),
            Action.Ui(UiAction.OpenResetConfirm),
        ))
        // Quantum protection is a switch: on in the fixture, so a tap turns it off.
        tap(Ids.SET_COMPOSE_DEFAULT_PQ_MLKEM)
        waitInputs(listOf(ViewInput.ComposeDefaultPqMlkem("off")))
        waitDispatched(listOf(Action.Settings(SettingsAction.SetComposeDefaultPqMlkem("off"))))

        // Connection: the network, then the node provider.
        choose("Network", "testnet4", Ids.SET_NETWORK)
        waitDispatched(listOf(Action.Settings(SettingsAction.SetNetwork("testnet4"))))
        tapText("Bitcoin node")
        for (o in listOf("Bitcoin Core", "Electrum server", "Custom…")) rule.onNode(hasTestTag(Ids.SET_NODE_PRESET) and hasText(o)).assertIsDisplayed()
        rule.onNode(hasTestTag(Ids.SET_NODE_PRESET) and hasText("Electrum server")).settledClick(rule)
        waitInputs(listOf(ViewInput.NodeIndex(1)))
        waitDispatched(listOf(Action.Settings(SettingsAction.SetNodePreset(1))))

        // General.
        tapText("About")
        tapText("Help")
        tapText("Questions and answers")
        tapText("Privacy")
        tapText("Terms and disclaimer")
        tap(Ids.OPEN_SOURCE)
        waitDispatched(listOf(
            Action.Settings(SettingsAction.OpenInfo("about")),
            Action.Settings(SettingsAction.OpenInfo("help")),
            Action.Settings(SettingsAction.OpenInfo("faq")),
            Action.Settings(SettingsAction.OpenInfo("privacy")),
            Action.Settings(SettingsAction.OpenInfo("terms")),
            Action.Settings(SettingsAction.OpenSource),
        ))
    }

    @Test fun composeDefaultsAndNotePolicyRowsDispatch() {
        launch("settings", Route.SETTINGS)
        choose("New notes", "Public", Ids.SET_COMPOSE_DEFAULT_VISIBILITY)
        waitInputs(listOf(ViewInput.ComposeDefaultVisibility("public")))
        waitDispatched(listOf(Action.Settings(SettingsAction.SetComposeDefaultVisibility("public"))))
        choose("Fee", "Fast", Ids.SET_COMPOSE_DEFAULT_FEE)
        waitInputs(listOf(ViewInput.ComposeDefaultFeeTier("fast")))
        waitDispatched(listOf(Action.Settings(SettingsAction.SetComposeDefaultFee("fast", ""))))
        choose("Pay from", "Ask each time", Ids.SET_COMPOSE_DEFAULT_PAYFROM)
        waitInputs(listOf(ViewInput.ComposeDefaultPayfrom("ask")))
        waitDispatched(listOf(Action.Settings(SettingsAction.SetComposeDefaultPayfrom("ask"))))
        choose("Coin selection", "Smallest coins first", Ids.SET_COMPOSE_DEFAULT_COINS)
        waitInputs(listOf(ViewInput.ComposeDefaultCoins("consolidate")))
        waitDispatched(listOf(Action.Settings(SettingsAction.SetComposeDefaultCoins("consolidate"))))
        // The gift is a field: typing is an input, Done commits it.
        rule.onNodeWithTag(Ids.SET_COMPOSE_DEFAULT_GIFT).performScrollTo().performTextReplacement("500")
        waitInputs(listOf(ViewInput.ComposeDefaultGift("500")))
        rule.onNodeWithTag(Ids.SET_COMPOSE_DEFAULT_GIFT).performImeAction()
        waitDispatched(listOf(Action.Settings(SettingsAction.SetComposeDefaultGift("500"))))
        // Note size and locktime.
        choose("Note size", "Compatible with older relays", Ids.SET_CHUNK)
        waitInputs(listOf(ViewInput.ChunkCustom(false)))
        waitDispatched(listOf(Action.Settings(SettingsAction.SetChunk("80"))))
        choose("Transaction locktime", "Zero", Ids.SET_LOCKTIME)
        waitInputs(listOf(ViewInput.LocktimeMode("zero")))
        waitDispatched(listOf(Action.Settings(SettingsAction.SetLocktime("zero", "0"))))
    }

    /** Each option of the open dialog, as its [tag]ged rows read: the name and the hint under it, or the name alone. */
    private fun optionTexts(tag: String): List<List<String>> = rule.onAllNodes(hasTestTag(tag) and SemanticsMatcher.keyIsDefined(SemanticsProperties.Selected))
        .fetchSemanticsNodes().map { n -> n.config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text } }

    @Test fun coinSelectionAndNoteSizeSayWhatEachOptionDoes() {
        launch("settings", Route.SETTINGS)
        rule.onNodeWithText("Delivery takes at least 330 sats per recipient.").performScrollTo().assertIsDisplayed()
        tapText("Coin selection")
        rule.waitUntil(WAIT_MS) { onText("Lowest fee now") == 1 }
        assertEquals(
            listOf(listOf("Fewest coins", "Lowest fee now"), listOf("Smallest coins first", "Tidies up small coins; the fee may be higher")),
            optionTexts(Ids.SET_COMPOSE_DEFAULT_COINS),
        )
        tapText("Cancel")
        tapText("Note size")
        rule.waitUntil(WAIT_MS) { onText("Split into 80-byte pieces") == 1 }
        assertEquals(
            listOf(
                listOf("Standard", "Up to 100,000 bytes in one piece"),
                listOf("Compatible with older relays", "Split into 80-byte pieces"),
                listOf("Custom", "Choose the piece size"),
            ),
            optionTexts(Ids.SET_CHUNK),
        )
        tapText("Cancel")
        rule.onNodeWithText("If a short note is rejected, try Compatible with older relays. Longer notes need a newer relay.").performScrollTo().assertIsDisplayed()
        // The other dialogs have no hints.
        tapText("New notes")
        rule.waitUntil(WAIT_MS) { count(Ids.SET_COMPOSE_DEFAULT_VISIBILITY) == 2 }
        assertEquals(listOf(listOf("Private"), listOf("Public")), optionTexts(Ids.SET_COMPOSE_DEFAULT_VISIBILITY))
        tapText("Cancel")
        assertEquals("reading the options changed nothing", emptyList<Action>(), model.app.dispatched())
        // Custom shows the piece size field.
        choose("Note size", "Custom", Ids.SET_CHUNK)
        waitInputs(listOf(ViewInput.ChunkCustom(true)))
        rule.waitUntil(WAIT_MS) { onText("Bytes per piece (20 to 100000)") == 1 }
    }

    @Test fun explorerCustomRowShowsItsFieldAndCommitsOnDone() {
        launch("settings", Route.SETTINGS)
        // Regtest has no preset: the only row is Custom, so its field shows; nothing is set, and the rows say so.
        assertEquals("the node row and the explorer row both say it is not set", 2, onText("Custom, not set"))
        rule.onNodeWithTag(Ids.SET_EXPLORER_CUSTOM).performScrollTo().performTextReplacement("https://mempool.example")
        waitInputs(listOf(ViewInput.ExplorerCustomText("https://mempool.example")))
        rule.onNodeWithTag(Ids.SET_EXPLORER_CUSTOM).performImeAction()
        waitDispatched(listOf(Action.Settings(SettingsAction.SetExplorerCustom("https://mempool.example"))))
    }

    /** The settings screen with the `settings` fixture's view changed by [edit]. */
    private fun launchSettingsWith(edit: (SettingsView) -> SettingsView) {
        val views = GraffitoApp.newFixture("settings").let { ScreenViews.of(it).also { _ -> it.close() } }
        direct = launchComposeAwaiting(
            rule, "the settings screen", readyTimeoutMs = WAIT_MS, ready = { count(Ids.SET_EXPLORER_CUSTOM) == 1 },
            content = { a ->
                a.setContent { GraffitoTheme { SettingsScreen(views.ui, edit(views.settings), {}, { 0L }, null) } }
            },
        )
    }

    // ---- Ask to unlock ----------------------------------------------------------------------------------------

    private val askSent = java.util.concurrent.CopyOnWriteArrayList<Action>()

    /** The settings screen on its own; [canAsk] is what the app told the shell, [on] the shell's value. */
    private fun launchAskToUnlock(canAsk: Boolean, on: Boolean) {
        val views = GraffitoApp.newFixture("settings").let { ScreenViews.of(it).also { _ -> it.close() } }
        direct = launchComposeAwaiting(
            rule, "the settings screen", readyTimeoutMs = WAIT_MS, ready = { count(Ids.SET_BLOCK_SCREENSHOTS) == 1 },
            content = { a ->
                a.setContent { GraffitoTheme { SettingsScreen(views.ui, views.settings.copy(askToUnlock = on), askSent::add, { 0L }, null, canAskToUnlock = canAsk) } }
            },
        )
    }

    private fun assertAskTapSends(on: Boolean, want: Boolean) {
        val n = rule.onNodeWithTag(Ids.SET_ASK_TO_UNLOCK).performScrollTo().assertIsDisplayed()
            .assertTextEquals("Ask to unlock", "Ask for your screen lock when Graffito opens.")
        if (on) n.assertIsSelected() else n.assertIsNotSelected()
        n.settledClick(rule)
        rule.waitUntil(WAIT_MS) { askSent.isNotEmpty() }
        assertEquals(listOf<Action>(Action.Settings(SettingsAction.SetAskToUnlock(want))), askSent.toList())
        // The view has not changed (a refused turn-off leaves it as it is), so neither has the switch.
        rule.waitForIdle()
        if (on) n.assertIsSelected() else n.assertIsNotSelected()
    }

    @Test fun askToUnlockOnAsksForOffAndStaysOnUntilTheViewSaysOff() {
        launchAskToUnlock(canAsk = true, on = true)
        assertAskTapSends(on = true, want = false)
    }

    @Test fun askToUnlockOffAsksForOn() {
        launchAskToUnlock(canAsk = true, on = false)
        assertAskTapSends(on = false, want = true)
    }

    @Test fun withoutAScreenLockThereIsNoAskToUnlockSwitch() {
        launchAskToUnlock(canAsk = false, on = false)
        rule.onNodeWithTag(Ids.SET_BLOCK_SCREENSHOTS).performScrollTo().assertIsDisplayed()
        assertEquals("no switch that does nothing", 0, count(Ids.SET_ASK_TO_UNLOCK))
    }

    /** The card shows the view's words, not its own: these are not the shell's, so a literal in the screen fails. */
    @Test fun aKeyKeptInSoftwareShowsTheAndroidWarning() {
        launchSettingsWith { it.copy(keyProtectionDegraded = true, keyWarningTitle = "Title from the view", keyWarningBody = "Body from the view.") }
        rule.onNodeWithText("Title from the view").performScrollTo().assertIsDisplayed()
        rule.onNodeWithText("Body from the view.").performScrollTo().assertIsDisplayed()
        assertEquals("no title of the screen's own", 0, onText("Key has less protection on this device"))
        assertEquals("Apple's title is gone", 0, onText("Key not protected by this device"))
        assertEquals("no key storage line", 0, storageLines())
    }

    /** The row merges its texts, so the line is its own node only in the unmerged tree. */
    private fun storageLines() = rule.onAllNodesWithTag(Ids.KEY_STORAGE, useUnmergedTree = true).fetchSemanticsNodes().size

    /** Where the phone keeps the key: the view's sentence as given, part of the Recovery phrase row and its tap target. */
    @Test fun theKeyStorageLineIsShownAsGivenInTheRecoveryPhraseRow() {
        launchSettingsWith { it.copy(keyStorageLine = "Line from the view.") }
        rule.onNodeWithTag(Ids.REVEAL_PRIVATE).performScrollTo().assertHasClickAction()
            .assertTextEquals("Recovery phrase", "And private keys. Needs your screen lock.", "Line from the view.")
        rule.onNodeWithTag(Ids.KEY_STORAGE, useUnmergedTree = true).assertIsDisplayed().assertTextEquals("Line from the view.")
    }

    /** With empty texts there is no line and no card, even when the view carries words for a card it does not ask for. */
    @Test fun emptyKeyTextsShowNothing() {
        launchSettingsWith { it.copy(keyStorageLine = "", keyProtectionDegraded = false, keyWarningTitle = "Title from the view", keyWarningBody = "Body from the view.") }
        rule.onNodeWithTag(Ids.REVEAL_PRIVATE).performScrollTo().assertIsDisplayed()
        assertEquals("no key storage line", 0, storageLines())
        assertEquals("no warning title", 0, onText("Title from the view"))
        assertEquals("no warning body", 0, onText("Body from the view."))
    }

    /**
     * The settings screen on its own, with this class as the shell of the explorer address: it numbers and echoes
     * inputs, and refuses an address with an `@` by putting [stored] back (what `on_set_explorer_custom` does; a
     * fixture's view never changes). [registry] is the saved instance state; [recreate] is a rotation.
     */
    private inner class ExplorerShell(val stored: String = "https://stored.example") {
        private val initial = GraffitoApp.newFixture("settings").let { ScreenViews.of(it).also { _ -> it.close() } }
        private var view by mutableStateOf(initial.settings.copy(explorerCustomText = stored))
        private var ui by mutableStateOf(initial.ui.copy(status = ""))
        private var applied by mutableLongStateOf(0L)
        private var registry by mutableStateOf(SaveableStateRegistry(null) { true })
        private var shown by mutableStateOf(true)
        private val actions = java.util.concurrent.CopyOnWriteArrayList<Action>()

        fun show() {
            direct = launchComposeAwaiting(
                rule, "the settings screen", readyTimeoutMs = WAIT_MS, ready = { count(Ids.SET_EXPLORER_CUSTOM) == 1 },
                content = { a ->
                    a.setContent {
                        CompositionLocalProvider(LocalSaveableStateRegistry provides registry, LocalInputApplied provides { applied }) {
                            if (shown) GraffitoTheme { SettingsScreen(ui, view, ::dispatch, ::input, null) }
                        }
                    }
                },
            )
        }

        private fun input(i: ViewInput): Long {
            if (i is ViewInput.ExplorerCustomText) view = view.copy(explorerCustomText = i.v1)
            return ++applied
        }

        private fun dispatch(a: Action) {
            actions += a
            // What `on_open_contacts` does: the status is cleared and Settings goes away.
            if (a == OPEN_CONTACTS) { ui = ui.copy(status = ""); shown = false }
            val address = ((a as? Action.Settings)?.v1 as? SettingsAction.SetExplorerCustom)?.v1 ?: return
            if ('@' in address) view = view.copy(explorerCustomText = stored)
            ui = ui.copy(status = if ('@' in address) REFUSED else "")
        }

        fun enter(text: String) {
            rule.onNodeWithTag(Ids.SET_EXPLORER_CUSTOM).performScrollTo().performTextReplacement(text)
            waitShown(text)
        }

        fun done() { rule.onNodeWithTag(Ids.SET_EXPLORER_CUSTOM).performImeAction() }

        fun waitShown(text: String) = rule.waitUntil(WAIT_MS) { editable(Ids.SET_EXPLORER_CUSTOM) == text }

        /** Move from the explorer field, which must have the focus, to another one. */
        fun leave() {
            rule.onNodeWithTag(Ids.SET_EXPLORER_CUSTOM).assertIsFocused()
            focusOther()
        }

        fun focusOther() {
            rule.onNodeWithTag(Ids.SET_COMPOSE_DEFAULT_GIFT).performScrollTo().settledClick(rule)
            rule.onNodeWithTag(Ids.SET_COMPOSE_DEFAULT_GIFT).assertIsFocused()
        }

        fun status(text: String) = rule.runOnIdle { ui = ui.copy(status = text) }

        fun assertCommits(message: String, vararg want: String) {
            rule.waitForIdle()
            assertEquals(message, want.map { Action.Settings(SettingsAction.SetExplorerCustom(it)) }, actions.toList())
        }

        /** The whole list of actions, and the status they left, once Settings is gone. */
        fun assertLeftFor(vararg want: Action) {
            rule.waitUntil(WAIT_MS) { count(Ids.SET_EXPLORER_CUSTOM) == 0 }
            rule.waitForIdle()
            assertEquals(want.toList(), actions.toList())
            assertEquals("no message for the next screen", "", ui.status)
        }

        /** Every value in the saved instance state, with the state objects opened. */
        fun saved(): List<Any?> {
            fun open(v: Any?): List<Any?> = when (v) {
                is State<*> -> open(v.value)
                is Map<*, *> -> (v.keys + v.values).flatMap(::open)
                is Iterable<*> -> v.flatMap(::open)
                else -> listOf(v)
            }
            return rule.runOnIdle { open(registry.performSave()) }
        }

        /** Save, drop the screen, and compose it again from what was saved. */
        fun recreate() {
            rule.runOnIdle {
                val values = registry.performSave()
                shown = false
                registry = SaveableStateRegistry(values) { true }
            }
            rule.waitForIdle()
            rule.runOnIdle { shown = true }
            rule.waitUntil(WAIT_MS) { count(Ids.SET_EXPLORER_CUSTOM) == 1 }
        }
    }

    /** Committed as Settings went away, the refusal came after the status was cleared and showed on Contacts. */
    @Test fun aRowCommitsAnUnfinishedEditBeforeItsOwnAction() {
        val shell = ExplorerShell().also { it.show() }
        shell.enter(LOGIN_ADDRESS)
        tap(Ids.OPEN_CONTACTS)
        shell.assertLeftFor(Action.Settings(SettingsAction.SetExplorerCustom(LOGIN_ADDRESS)), OPEN_CONTACTS)
    }

    @Test fun aRowCommitsAValidUnfinishedEditOnce() {
        val shell = ExplorerShell().also { it.show() }
        shell.enter("https://other.example")
        tap(Ids.OPEN_CONTACTS)
        shell.assertLeftFor(Action.Settings(SettingsAction.SetExplorerCustom("https://other.example")), OPEN_CONTACTS)
    }

    /** Settings with an unfinished gift, left by [leave]: the gift is sent, then [action], and nothing when the screen has gone. */
    private fun leftWithAnUnfinishedGift(action: Action, composeOnly: Boolean = false, leave: () -> Unit) {
        TestEnv.touchMode() // out of it a cleared focus goes to the first field
        val v = fixtureViews("settings")
        val shown = mutableStateOf(v.copy(settings = v.settings.copy(settingsComposeOnly = composeOnly)))
        launchViews("Settings", shown, Ids.SET_COMPOSE_DEFAULT_GIFT)
        rule.onNodeWithTag(Ids.SET_COMPOSE_DEFAULT_GIFT).performScrollTo().settledClick(rule)
        rule.onNodeWithTag(Ids.SET_COMPOSE_DEFAULT_GIFT).performTextReplacement("500")
        rule.onNodeWithTag(Ids.SET_COMPOSE_DEFAULT_GIFT).assertIsFocused()
        assertEquals("not sent while typing", emptyList<Action>(), sent.toList())
        leave()
        waitSent(listOf(Action.Settings(SettingsAction.SetComposeDefaultGift("500")), action))
        rule.runOnIdle { shown.value = fixtureViews("coins") }
        rule.waitUntil(WAIT_MS) { count(Ids.SET_COMPOSE_DEFAULT_GIFT) == 0 }
        rule.waitForIdle()
        assertEquals("sent once", emptyList<Action>(), sent.toList())
    }

    @Test fun aTabCommitsAnUnfinishedEditBeforeItLeaves() =
        leftWithAnUnfinishedGift(Action.Ui(UiAction.SelectTab(ShellTab.WALLET))) { rule.onNodeWithTag(Ids.TAB_WALLET).settledClick(rule) }

    @Test fun systemBackCommitsAnUnfinishedEditBeforeItLeaves() =
        leftWithAnUnfinishedGift(Action.Ui(UiAction.NavBack)) { direct!!.onActivity { it.onBackPressedDispatcher.onBackPressed() } }

    @Test fun theBackArrowOfTheWritingDefaultsCommitsAnUnfinishedEditFirst() =
        leftWithAnUnfinishedGift(Action.Ui(UiAction.NavBack), composeOnly = true) { rule.onNodeWithTag(Ids.NAV_BACK).settledClick(rule) }

    @Test fun aRefusedAddressEnteredAgainIsSentAgain() {
        val shell = ExplorerShell().also { it.show() }
        shell.enter(LOGIN_ADDRESS)
        shell.done()
        shell.waitShown(shell.stored)
        shell.enter(LOGIN_ADDRESS)
        shell.done()
        shell.assertCommits("the same text after a refusal is a new commit", LOGIN_ADDRESS, LOGIN_ADDRESS)
    }

    /** The colour a text node is drawn in. */
    private fun textColor(node: androidx.compose.ui.test.SemanticsNodeInteraction): androidx.compose.ui.graphics.Color {
        val out = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
        rule.runOnUiThread { node.fetchSemanticsNode().config[androidx.compose.ui.semantics.SemanticsActions.GetTextLayoutResult].action!!(out) }
        return out.single().layoutInput.style.color
    }

    @Test fun aStatusShowsWithTheListAtTheTopAndGoesWhenCleared() {
        val shell = ExplorerShell().also { it.show() }
        // The list is at its top and is not scrolled here: the message has to come to the user.
        rule.onNodeWithText("Key and account").assertIsDisplayed()
        assertEquals("nothing pinned without a message", 0, count(Ids.STATUS))
        shell.status("authentication cancelled")
        rule.onNodeWithTag(Ids.STATUS).assertIsDisplayed()
        rule.onNodeWithText("Key and account").assertIsDisplayed()
        assertEquals("shown once", 1, onText("authentication cancelled"))
        assertEquals("announced", LiveRegionMode.Polite, rule.onNodeWithTag(Ids.STATUS).fetchSemanticsNode().config.getOrNull(SemanticsProperties.LiveRegion))
        // A message is not marked as an error: it has the colour of a row's title, not of the destructive row's.
        assertEquals(textColor(rule.onNodeWithTag(Ids.STATUS)), textColor(rule.onNodeWithText("About", useUnmergedTree = true)))
        assertNotEquals(textColor(rule.onNodeWithTag(Ids.STATUS)), textColor(rule.onNodeWithText("Use a different key…", useUnmergedTree = true)))
        // The list ends above the message, so the last row can still be reached.
        val last = rule.onNodeWithTag(Ids.OPEN_RESET_CONFIRM).performScrollTo().assertIsDisplayed().fetchSemanticsNode().boundsInWindow
        assertTrue("the last row is above the message", last.bottom <= rule.onNodeWithTag(Ids.STATUS).fetchSemanticsNode().boundsInWindow.top)
        shell.status("")
        assertEquals("a cleared message goes", 0, count(Ids.STATUS))
    }

    @Test fun aRefusedAddressSaysWhyWhileTheFieldHasTheFocus() {
        val shell = ExplorerShell().also { it.show() }
        rule.onNodeWithTag(Ids.SET_EXPLORER_CUSTOM).performScrollTo().settledClick(rule)
        shell.enter(LOGIN_ADDRESS)
        shell.done()
        shell.waitShown(shell.stored)
        rule.onNodeWithText(REFUSED).assertIsDisplayed()
        val field = rule.onNodeWithTag(Ids.SET_EXPLORER_CUSTOM).assertIsFocused().assertIsDisplayed().fetchSemanticsNode().boundsInWindow
        assertTrue("the message does not cover the field", field.bottom <= rule.onNodeWithTag(Ids.STATUS).fetchSemanticsNode().boundsInWindow.top)
    }

    @Test fun leavingAFieldTheShellRewroteCommitsNothing() {
        val shell = ExplorerShell().also { it.show() }
        shell.enter(LOGIN_ADDRESS)
        shell.done()
        shell.waitShown(shell.stored)
        shell.leave()
        shell.assertCommits("the value the shell put back is not the user's edit", LOGIN_ADDRESS)
    }

    @Test fun doneThenLeavingCommitsOnce() {
        val shell = ExplorerShell().also { it.show() }
        shell.enter("https://mempool.example")
        shell.done()
        shell.leave()
        shell.assertCommits("one edit, one commit", "https://mempool.example")
    }

    @Test fun savedStateHoldsNoCopyOfACommittedAddress() {
        val shell = ExplorerShell().also { it.show() }
        val before = shell.saved().count { it == true }
        shell.enter(LOGIN_ADDRESS)
        val typed = shell.saved()
        // The control: the field's own "focused" flag has turned true in what is read here.
        assertTrue("the saved values are really read", typed.count { it == true } > before)
        assertTrue("no text while typing", typed.none { "s3cret" in it.toString() })
        shell.done()
        shell.waitShown(shell.stored)
        assertTrue("no text after the refusal", shell.saved().none { "s3cret" in it.toString() })
    }

    @Test fun anUncommittedEditIsCommittedOnceAcrossARotation() {
        val shell = ExplorerShell().also { it.show() }
        shell.enter("https://mempool.example")
        // The field commits when it goes away with the focus; coming back and leaving again adds nothing.
        shell.recreate()
        shell.focusOther()
        shell.assertCommits("the edit is committed once across a rotation", "https://mempool.example")
    }

    @Test fun commitFieldsCommitWhenTheUserLeavesThem() {
        launch("settings-electrum-node", Route.SETTINGS)
        // The custom fee rate: typing is an input; moving to another field is the commit, not only the keyboard's Done.
        rule.onNodeWithTag(Ids.SET_COMPOSE_DEFAULT_FEE).performScrollTo().settledClick(rule)
        rule.onNodeWithTag(Ids.SET_COMPOSE_DEFAULT_FEE).performTextReplacement("5")
        waitInputs(listOf(ViewInput.ComposeDefaultFeeRate("5")))
        rule.onNodeWithTag(Ids.NODE_ADDRESS_FIELD).performScrollTo().settledClick(rule)
        waitDispatched(listOf(Action.Settings(SettingsAction.SetComposeDefaultFee("custom", "5"))))
    }

    @Test fun customNodeRowHasAnEsploraUrlFieldAndOneSaveButton() {
        launch("settings", Route.SETTINGS)
        // The fixture selects the last row, Custom.
        assertEquals("no Core fields on the Custom row", 0, count(Ids.NODE_PASS_FIELD))
        // Nothing to save yet, and a URL that is not https:// is not savable.
        rule.onNodeWithTag(Ids.SET_NODE_CUSTOM).performScrollTo().assertIsNotEnabled()
        rule.onNodeWithTag(Ids.NODE_ADDRESS_FIELD).performTextReplacement("http://esplora.example/api")
        waitInputs(listOf(ViewInput.NodeCustomText("http://esplora.example/api")))
        rule.onNodeWithTag(Ids.SET_NODE_CUSTOM).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.NODE_ADDRESS_FIELD).performTextReplacement("https://esplora.example/api")
        waitInputs(listOf(ViewInput.NodeCustomText("https://esplora.example/api")))
        rule.onNodeWithTag(Ids.SET_NODE_CUSTOM).assertIsEnabled().settledClick(rule)
        waitDispatched(listOf(Action.Settings(SettingsAction.SetNodeCustom("https://esplora.example/api"))))
    }

    @Test fun customNodeSetShowsItsHostAndAGiftBelowTheMinimumShowsItsError() {
        launch("settings-custom-node-set", Route.SETTINGS)
        assertTrue("the node row names the host", onText("Custom · mempool.example") >= 1)
        rule.onNodeWithText("A gift must be at least 330 sats. Enter 330 or more.").performScrollTo().assertIsDisplayed()
    }

    @Test fun coreNodeAddressCredentialsAreMaskedAndSavedInOrder() {
        launch("settings-core-node", Route.SETTINGS)
        // Plain host:port, never the storage prefix.
        assertEquals("192.168.1.10:18443", editable(Ids.NODE_ADDRESS_FIELD))
        assertEquals(0, onText("bitcoind+"))
        assertEquals("fixture-user", editable(Ids.NODE_USER_FIELD))
        // The password is masked until the eye is tapped, and no field offers autofill.
        rule.onNodeWithTag(Ids.NODE_PASS_FIELD).performScrollTo()
        assertFalse("masked", editable(Ids.NODE_PASS_FIELD).contains("fixture-not-a-password"))
        rule.onNodeWithContentDescription("Show password").settledClick(rule)
        assertEquals("fixture-not-a-password", editable(Ids.NODE_PASS_FIELD))
        rule.onNodeWithContentDescription("Hide password").settledClick(rule)
        assertFalse(editable(Ids.NODE_PASS_FIELD).contains("fixture-not-a-password"))
        var autofill = -1
        scenario!!.onActivity { autofill = it.window.decorView.rootView.importantForAutofill }
        assertEquals(android.view.View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS, autofill)
        // The health line is the shell's; a warning has its own icon.
        rule.onNodeWithContentDescription("Warning").performScrollTo().assertIsDisplayed()
        rule.onNodeWithTag(Ids.NODE_HEALTH).performScrollTo()
        assertEquals("Connected · block 4,603", textOf(Ids.NODE_HEALTH))
        assertEquals(
            "Senders of notes from outside the app won't show. Turn on txindex on your node to fix this.",
            textOf("settings.node-health-caveat"),
        )
        // Remember the password: a switch (on in the fixture), sent as an input then an action.
        tap(Ids.SET_NODE_CORE_SAVE_CREDS)
        waitInputs(listOf(ViewInput.NodeCoreSaveCreds(false)))
        waitDispatched(listOf(Action.Settings(SettingsAction.SetNodeCoreSaveCreds(false))))
        // Typing the user is an input; Save sends the credentials first, then the address (flow F03's order).
        rule.onNodeWithTag(Ids.NODE_USER_FIELD).performScrollTo().performTextReplacement("fixture-user-2")
        waitInputs(listOf(ViewInput.NodeCoreUser("fixture-user-2")))
        tap(Ids.SET_NODE_CORE_CREDS)
        waitDispatched(listOf(
            Action.Settings(SettingsAction.SetNodeCoreCreds("fixture-user-2", RedactedSecret("fixture-not-a-password"))),
            Action.Settings(SettingsAction.SetNodeAddress("192.168.1.10:18443")),
        ))
        // Done on the address commits the address alone.
        rule.onNodeWithTag(Ids.NODE_ADDRESS_FIELD).performScrollTo().performImeAction()
        waitDispatched(listOf(Action.Settings(SettingsAction.SetNodeAddress("192.168.1.10:18443"))))
    }

    @Test fun electrumNodeAddressHealthAndCustomFeeRate() {
        launch("settings-electrum-node", Route.SETTINGS)
        assertEquals("192.168.1.10:60401", editable(Ids.NODE_ADDRESS_FIELD))
        assertEquals("no credentials for an Electrum server", 0, count(Ids.NODE_PASS_FIELD))
        rule.onNodeWithTag(Ids.NODE_HEALTH).performScrollTo()
        assertEquals("Connected · Electrum server 0.10.9 · block 4,603", textOf(Ids.NODE_HEALTH))
        rule.onNodeWithContentDescription("Connected").assertIsDisplayed()
        tap(Ids.SET_NODE_ELECTRUM_ADDRESS)
        waitDispatched(listOf(Action.Settings(SettingsAction.SetNodeElectrumAddress("192.168.1.10:60401"))))
        // The fixture's fee is the custom tier at 3 sat/vB: its field shows and commits.
        assertEquals("3", editable(Ids.SET_COMPOSE_DEFAULT_FEE))
        rule.onNodeWithTag(Ids.SET_COMPOSE_DEFAULT_FEE).performScrollTo().performTextReplacement("4")
        waitInputs(listOf(ViewInput.ComposeDefaultFeeRate("4")))
        rule.onNodeWithTag(Ids.SET_COMPOSE_DEFAULT_FEE).performImeAction()
        waitDispatched(listOf(Action.Settings(SettingsAction.SetComposeDefaultFee("custom", "4"))))
    }

    @Test fun resetConfirmDialogRemovesTheKeyOnlyWhenConfirmed() {
        launch("modal-reset-confirm", Route.SETTINGS)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_RESET_CONFIRM) == 1 }
        rule.onNodeWithText("Use a different key?").assertIsDisplayed()
        // What is lost without a copy, always shown: the wallet's key, and the quantum key saved with it.
        for (words in listOf(
            "First back up your recovery phrase or private key, and any quantum key. They are deleted from this device for good.",
            "Your notes and funds stay on the chain. Import the same keys to get them back.",
        )) rule.onNodeWithText(words).performScrollTo().assertIsDisplayed()
        tap(Ids.RESET_IDENTITY)
        waitDispatched(listOf(Action.Modals(ModalsAction.ResetIdentity)))
        rule.onAllNodesWithTag(Ids.NAV_BACK).filterToOne(hasText("Cancel")).settledClick(rule)
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    // ---- contacts ------------------------------------------------------------------------------

    @Test fun contactsPickerSectionsRowsAndActions() {
        launch("contacts", Route.CONTACTS)
        val v = model.views.value!!
        rule.onNodeWithText("Send to").assertIsDisplayed()
        for (h in listOf("Note to yourself", "Send to an address", "Recent")) rule.onNodeWithText(h).performScrollTo().assertIsDisplayed()
        assertEquals("Contact A", textOf(Ids.contactRowName(0)))
        assertEquals(1, count(Ids.contactRow(1)))
        // The contact with a quantum key says so in words, not with a badge; the other says nothing.
        assertEquals(1, onText("Quantum key"))
        // The scanner ships, so the scan entry is offered once (its dispatch is ScannerScreensTest's).
        assertEquals(1, count(Ids.CONTACT_SCAN))
        // Self, a recent contact and a typed address.
        rule.onNodeWithText("My notebook").assertIsDisplayed()
        rule.onAllNodesWithTag(Ids.PICK_CONTACT)[0].settledClick(rule)
        tap(Ids.contactRow(0))
        rule.onNodeWithText("Bitcoin address").performScrollTo().performTextReplacement("bcrt1qexamplefixtureaddress")
        waitInputs(listOf(ViewInput.ContactInput("bcrt1qexamplefixtureaddress")))
        tapText("Use this address")
        waitDispatched(listOf(
            Action.Contacts(ContactsAction.PickContact("self")),
            Action.Contacts(ContactsAction.PickContact(v.ui.contacts[0].address)),
            Action.Contacts(ContactsAction.PickContact("bcrt1qexamplefixtureaddress")),
        ))
        // Each row's menu: Edit contact and Remove.
        rule.onAllNodesWithContentDescription("Contact options")[0].performScrollTo().settledClick(rule)
        tap(Ids.START_RENAME)
        rule.onAllNodesWithContentDescription("Contact options")[1].performScrollTo().settledClick(rule)
        tap(Ids.CONFIRM_REMOVE)
        waitDispatched(listOf(
            Action.Ui(UiAction.StartRename(v.ui.contacts[0].address, "Contact A", true)),
            Action.Contacts(ContactsAction.ConfirmRemove(v.ui.contacts[1].address, "")),
        ))
        rule.onNodeWithTag(Ids.NAV_BACK).settledClick(rule)
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    @Test fun invalidAddressShowsTheShellsErrorUnderTheField() {
        launch("contacts-invalid-address", Route.CONTACTS)
        rule.onNodeWithText("This isn't a regtest address. Check it and try again.").performScrollTo().assertIsDisplayed()
    }

    @Test fun emptyContactsShowNoRecentSection() {
        launch("contacts-empty", Route.CONTACTS)
        rule.onNodeWithText("Send to an address").assertIsDisplayed()
        assertEquals(0, onText("Recent"))
        rule.onNodeWithText("No contacts yet").performScrollTo().assertIsDisplayed()
        rule.onNodeWithText("People you write to appear here.").performScrollTo().assertIsDisplayed()
    }

    @Test fun sweepPickerHasNoSelfRowAndExplainsBeforeTheField() {
        launch("contacts-sweep", Route.CONTACTS)
        rule.onNodeWithText("Send all funds to").assertIsDisplayed()
        assertEquals(0, onText("Note to yourself"))
        assertEquals(0, onText("My notebook"))
        val explanation = rule.onNodeWithText("Every notebook's coins go to this address in one transaction. The network fee comes out of the total.")
            .performScrollTo().fetchSemanticsNode().boundsInRoot
        val field = rule.onNodeWithText("Bitcoin address").fetchSemanticsNode().boundsInRoot
        assertTrue("the explanation is above the field", explanation.bottom <= field.top + 1f)
        rule.onNodeWithText("Bitcoin address").performScrollTo().performTextReplacement("bcrt1qexamplefixtureaddress")
        rule.onNodeWithText("Send all funds here").performScrollTo().settledClick(rule)
        waitDispatched(listOf(Action.Contacts(ContactsAction.PickContact("bcrt1qexamplefixtureaddress"))))
    }

    // ---- contacts opened from Settings (pick mode "manage") --------------------------------------

    private val sent = java.util.concurrent.CopyOnWriteArrayList<Action>()

    private fun fixtureViews(name: String): ScreenViews = GraffitoApp.newFixture(name).let { ScreenViews.of(it).also { _ -> it.close() } }

    /** The app's content on [views], which a test may change; what it sends goes to [sent]. */
    private fun launchViews(what: String, views: androidx.compose.runtime.MutableState<ScreenViews>, tag: String) {
        direct = launchComposeAwaiting(
            rule, what, readyTimeoutMs = WAIT_MS, ready = { count(tag) == 1 },
            content = { a -> a.setContent { GraffitoTheme { GraffitoContent(views.value, sent::add) } } },
        )
    }

    private fun waitSent(want: List<Action>) {
        try { rule.waitUntil(WAIT_MS) { sent.toList() == want } } catch (e: Throwable) { /* the assert below says what differs */ }
        assertEquals(want, sent.toList())
        sent.clear()
    }

    private fun isHeading(text: String) =
        rule.onNode(hasText(text) and SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading)).performScrollTo().assertIsDisplayed()

    /** What TalkBack says a double tap on contact row [i] does; null when the row does not say. */
    private fun rowTapLabel(i: Int): String? = rule.onNodeWithTag(Ids.contactRow(i)).fetchSemanticsNode().config[SemanticsActions.OnClick].label

    @Test fun theWritingDefaultsOfADraftHaveNoContactsRow() {
        val v = fixtureViews("settings")
        launchViews("the writing defaults", mutableStateOf(v.copy(settings = v.settings.copy(settingsComposeOnly = true))), Ids.SET_COMPOSE_DEFAULT_GIFT)
        rule.onNodeWithText("Writing defaults").assertIsDisplayed()
        assertEquals(0, count(Ids.OPEN_CONTACTS))
    }

    @Test fun contactsFromSettingsAddsAndEditsAndSendsToNobody() {
        launch("contacts-manage", Route.CONTACTS)
        val v = model.views.value!!
        rule.onNodeWithText("Contacts").assertIsDisplayed()
        for (h in listOf("Add a contact", "Your contacts")) isHeading(h)
        for (t in listOf("Send to", "Note to yourself", "My notebook", "Send to an address", "Use this address", "Recent")) assertEquals(t, 0, onText(t))
        assertEquals("no row for my own notebook, only the button", 1, count(Ids.PICK_CONTACT))
        rule.onNodeWithTag(Ids.PICK_CONTACT).performScrollTo().assertIsNotEnabled().assertHeightIsAtLeast(48.dp)
        // A row, a typed address (Done on the keyboard is the button) and the scanner.
        assertEquals("Edit contact", rowTapLabel(0))
        rule.onNodeWithTag(Ids.contactRow(0)).performScrollTo().assertHeightIsAtLeast(48.dp)
        tap(Ids.contactRow(0))
        rule.onNodeWithText("Bitcoin address").performScrollTo().performTextReplacement("bcrt1qexamplefixtureaddress")
        waitInputs(listOf(ViewInput.ContactInput("bcrt1qexamplefixtureaddress")))
        tapText("Add contact")
        tap(Ids.CONTACT_SCAN)
        waitDispatched(listOf(
            Action.Contacts(ContactsAction.PickContact(v.ui.contacts[0].address)),
            Action.Contacts(ContactsAction.PickContact("bcrt1qexamplefixtureaddress")),
            Action.Contacts(ContactsAction.ContactScan),
        ))
        // The row's tap edits, so its menu has Remove alone.
        rule.onAllNodesWithContentDescription("Contact options")[1].performScrollTo().settledClick(rule)
        rule.waitUntil(WAIT_MS) { count(Ids.CONFIRM_REMOVE) == 1 }
        assertEquals("one way to edit", 0, count(Ids.START_RENAME))
        tap(Ids.CONFIRM_REMOVE)
        waitDispatched(listOf(Action.Contacts(ContactsAction.ConfirmRemove(v.ui.contacts[1].address, ""))))
        rule.onNodeWithTag(Ids.NAV_BACK).settledClick(rule)
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    @Test fun aPickersRowsDoNotSayTheyEdit() {
        launch("contacts", Route.CONTACTS)
        assertEquals(null, rowTapLabel(0))
    }

    @Test fun contactsFromSettingsSaysWhatIsWrongUnderTheField() {
        val v = fixtureViews("contacts-manage")
        val views = mutableStateOf(v.copy(ui = v.ui.copy(status = CONTACTS_FULL)))
        launchViews("contacts with a status", views, Ids.CONTACT_SCAN)
        for (line in listOf(CONTACTS_FULL, "This isn't a regtest address. Check it and try again.")) {
            views.value = v.copy(ui = v.ui.copy(status = line))
            rule.waitUntil(WAIT_MS) { onText(line) == 1 }
            val status = rule.onNodeWithText(line, useUnmergedTree = true).performScrollTo().assertIsDisplayed().fetchSemanticsNode().boundsInRoot
            val button = rule.onNodeWithText("Add contact").fetchSemanticsNode().boundsInRoot
            assertTrue("above the button, so under the field", status.bottom <= button.top + 1f)
        }
    }

    @Test fun contactsFromSettingsSaysHowToAddTheFirstOne() {
        val v = fixtureViews("contacts-empty")
        launchViews("contacts with nobody", mutableStateOf(v.copy(ui = v.ui.copy(pickMode = "manage"))), Ids.CONTACT_SCAN)
        rule.onNodeWithText("No contacts yet").performScrollTo().assertIsDisplayed()
        rule.onNodeWithText("Add one above. People you write to appear here too.").performScrollTo().assertIsDisplayed()
        assertEquals(0, onText("Your contacts"))
    }

    /** The editor over Contacts opened from Settings, for an address that is not in the list. */
    private fun newContactViews(): ScreenViews {
        val v = fixtureViews("modal-rename-address")
        return v.copy(ui = v.ui.copy(pickMode = "manage", renameAddress = NEW_ADDRESS), modalsView = v.modalsView.copy(renameInput = "", renameSynced = false))
    }

    @Test fun anAddressThatIsNotSavedOpensAsANewContact() {
        launchViews("the new contact dialog", mutableStateOf(newContactViews()), Ids.MODAL_RENAME_ADDRESS)
        rule.onNodeWithText("New contact").assertIsDisplayed()
        for (t in listOf("Edit contact", "Name this contact")) assertEquals(t, 0, onText(t))
        rule.onNodeWithTag(Ids.SAVE_RENAME).assertTextEquals("Save").assertHeightIsAtLeast(48.dp)
        // The whole address, to compare a scan with; and neither field has to be filled in.
        rule.onNodeWithText(NEW_ADDRESS.chunked(4).joinToString(" ")).assertIsDisplayed()
        assertEquals("under the name and under the key", 2, rule.onAllNodesWithText("Optional", useUnmergedTree = true).fetchSemanticsNodes().size)
        rule.onNodeWithTag(Ids.MODAL_RENAME_ADDRESS_FIELD).performTextReplacement("Carol")
        tap(Ids.SAVE_RENAME)
        tap(Ids.CANCEL_RENAME)
        waitSent(listOf(Action.Modals(ModalsAction.SaveRename("Carol")), Action.Ui(UiAction.CancelRename)))
    }

    /** The shell adds the contact as soon as it accepts a key; the title does not change under the user, and Save goes on. */
    @Test fun aNewContactStaysNewWhenItsKeyIsAccepted() {
        val v = newContactViews()
        val views = mutableStateOf(v)
        launchViews("the new contact dialog", views, Ids.MODAL_RENAME_ADDRESS)
        rule.onNodeWithTag(Ids.MODAL_RENAME_ADDRESS_FIELD).performTextReplacement("Carol")
        rule.onNodeWithText("Quantum public key").performScrollTo().performTextReplacement("pq-key-fixture")
        tap(Ids.SAVE_RENAME)
        waitSent(listOf(Action.Ui(UiAction.ContactPqSet("pq-key-fixture"))))
        val added = v.ui.contacts[0].copy(address = NEW_ADDRESS, name = "", pq = true)
        views.value = v.copy(ui = v.ui.copy(contacts = v.ui.contacts + added, renamePqDisplay = "ML-KEM-768 key"))
        waitSent(listOf(Action.Modals(ModalsAction.SaveRename("Carol"))))
        assertEquals(1, onText("New contact"))
    }

    /** The list filled up while the editor was open: the key's refusal is under the key field, and nothing is saved. */
    @Test fun aFullListIsSaidWhereKeyErrorsAre() {
        val v = newContactViews()
        launchViews("the new contact dialog with a refusal", mutableStateOf(v.copy(modalsView = v.modalsView.copy(renamePqInput = "pq-key-fixture", renamePqError = CONTACTS_FULL))), Ids.MODAL_RENAME_ADDRESS)
        val error = rule.onNodeWithText(CONTACTS_FULL, useUnmergedTree = true).performScrollTo().assertIsDisplayed().fetchSemanticsNode().boundsInRoot
        val file = rule.onNodeWithTag(Ids.CONTACT_PQ_FILE).fetchSemanticsNode().boundsInRoot
        val name = rule.onNodeWithTag(Ids.MODAL_RENAME_ADDRESS_FIELD).fetchSemanticsNode().boundsInRoot
        assertTrue("between the name and From file…", name.bottom <= error.top + 1f && error.bottom <= file.top + 1f)
        tap(Ids.SAVE_RENAME)
        waitSent(listOf(Action.Ui(UiAction.ContactPqSet("pq-key-fixture"))))
    }

    /** A saved contact without a name, tapped in Settings: not a new one. */
    @Test fun aSavedContactWithoutANameIsNotNew() {
        val v = newContactViews()
        val saved = v.copy(ui = v.ui.copy(renameAddress = v.ui.contacts[1].address))
        val views = mutableStateOf(saved)
        launchViews("the editor of a nameless contact", views, Ids.MODAL_RENAME_ADDRESS)
        rule.onNodeWithText("Edit contact").assertIsDisplayed()
        for (t in listOf("New contact", "Name this contact")) assertEquals(t, 0, onText(t))
        assertEquals(0, rule.onAllNodesWithText("Optional", useUnmergedTree = true).fetchSemanticsNodes().size)
        // A picker's own words stay.
        views.value = saved.copy(ui = saved.ui.copy(pickMode = "compose"))
        rule.waitUntil(WAIT_MS) { onText("Name this contact") == 1 }
    }

    @Test fun theRemoveQuestionSaysWhatGoesInEveryMode() {
        val v = fixtureViews("modal-confirm-remove-address")
        val views = mutableStateOf(v)
        launchViews("the remove question", views, Ids.MODAL_CONFIRM_REMOVE)
        for (mode in listOf("compose", "sweep", "manage")) {
            views.value = v.copy(ui = v.ui.copy(pickMode = mode))
            rule.waitForIdle()
            rule.onNodeWithText("Any name or quantum key saved with it is deleted. Sending to this address again adds it back without them.").assertIsDisplayed()
        }
    }

    @Test fun renameContactDialogSendsNameSavesAndCancels() {
        launch("modal-rename-address", Route.CONTACTS)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_RENAME_ADDRESS) == 1 }
        // A contact that already has a name is renamed; the old Set button is gone, Save does it.
        rule.onNodeWithText("Edit contact").assertIsDisplayed()
        assertEquals(0, onText("Set quantum key"))
        assertEquals("Contact A", editable(Ids.MODAL_RENAME_ADDRESS_FIELD))
        rule.onNodeWithText("Quantum public key").assertIsDisplayed()
        rule.onNodeWithTag(Ids.MODAL_RENAME_ADDRESS_FIELD).performTextReplacement("Contact B")
        waitInputs(listOf(ViewInput.RenameInput("Contact B")))
        tap(Ids.SAVE_RENAME)
        waitDispatched(listOf(Action.Modals(ModalsAction.SaveRename("Contact B"))))
        tap(Ids.CANCEL_RENAME)
        waitDispatched(listOf(Action.Ui(UiAction.CancelRename)))
    }

    @Test fun savePastedQuantumKeyAppliesItBeforeSaving() {
        launch("modal-rename-address", Route.CONTACTS)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_RENAME_ADDRESS) == 1 }
        rule.onNodeWithText("Quantum public key").performTextReplacement("pq-key-fixture")
        waitInputs(listOf(ViewInput.RenamePqInput("pq-key-fixture")))
        tap(Ids.SAVE_RENAME)
        // Save sets the pasted key first; the name is saved only once the shell has accepted the key (it has not
        // here: a fixture's view does not change), so the dialog is still the one the user is looking at.
        waitDispatched(listOf(Action.Ui(UiAction.ContactPqSet("pq-key-fixture"))))
        assertEquals(1, count(Ids.MODAL_RENAME_ADDRESS))
    }

    private var direct: ActivityScenario<ComponentActivity>? = null

    /** The rename dialog for a contact that already has a quantum key, composed on its own: a fixture's view never changes, so it records the callbacks. */
    private fun renameDialogWithKey(calls: MutableList<String>) {
        val views = GraffitoApp.newFixture("modal-rename-address").let { ScreenViews.of(it).also { _ -> it.close() } }
        val ui = views.ui.copy(renamePqDisplay = "ML-KEM-768 key")
        direct = launchComposeAwaiting(
            rule, "the rename dialog with a quantum key", readyTimeoutMs = WAIT_MS,
            ready = { count(Ids.MODAL_RENAME_ADDRESS) == 1 },
            content = { a ->
                a.setContent {
                    GraffitoTheme {
                        RenameContactDialog(
                            ui, views.modalsView, onName = { 0L }, onPqText = { 0L },
                            onPqSet = { calls += "set" }, onPqRemove = { calls += "remove" }, onPqFile = {},
                            onSave = { calls += "save" }, onCancel = { calls += "cancel" },
                        )
                    }
                }
            },
        )
    }

    @Test fun removingTheQuantumKeyWaitsForSave() {
        val calls = ArrayList<String>()
        renameDialogWithKey(calls)
        tap(Ids.CONTACT_PQ_REMOVE)
        rule.waitForIdle()
        assertEquals("Remove alone changes nothing", emptyList<String>(), calls)
        tap(Ids.CANCEL_RENAME)
        rule.waitUntil(WAIT_MS) { calls.isNotEmpty() }
        assertEquals("Cancel drops the pending removal", listOf("cancel"), calls)
    }

    @Test fun removeThenSaveRemovesTheKeyBeforeSavingTheName() {
        val calls = ArrayList<String>()
        renameDialogWithKey(calls)
        tap(Ids.CONTACT_PQ_REMOVE)
        tap(Ids.SAVE_RENAME)
        rule.waitUntil(WAIT_MS) { calls.size >= 2 }
        assertEquals(listOf("remove", "save"), calls)
    }

    @Test fun quantumKeyCanBeReadFromAFile() {
        launch("modal-rename-address", Route.CONTACTS)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_RENAME_ADDRESS) == 1 }
        tap(Ids.CONTACT_PQ_FILE)
        waitDispatched(listOf(Action.Modals(ModalsAction.ContactPqFile)))
    }

    @Test fun removeContactDialogRemovesOrCancels() {
        launch("modal-confirm-remove-address", Route.CONTACTS)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_CONFIRM_REMOVE) == 1 }
        assertTrue(onText("Contact A") >= 1)
        tap(Ids.REMOVE_CONTACT)
        waitDispatched(listOf(Action.Modals(ModalsAction.RemoveContact(model.views.value!!.ui.confirmRemoveAddress))))
        tap(Ids.CANCEL_REMOVE)
        waitDispatched(listOf(Action.Ui(UiAction.CancelRemove)))
        assertTrue(count(Ids.MODAL_CONFIRM_REMOVE) <= 1)
    }

    private companion object {
        val OPEN_CONTACTS: Action = Action.Settings(SettingsAction.OpenContacts)
        /** The shell's `copy::CONTACTS_FULL`. */
        const val CONTACTS_FULL = "Your contacts are full: 100 across all networks. Remove one first."
        /** In no fixture's list. */
        const val NEW_ADDRESS = "bcrt1p90h6z3p36n9hrzy7580h5l429uwchyg8uc9sz4jwzhdtuhqdl5eqkcyx0f"
        /** The shell's refusal (`EXPLORER_LOGIN` in its settings.rs). */
        const val REFUSED = "Block explorer: enter the address without a login"
        /** An address with a made-up login: the shell refuses it. */
        const val LOGIN_ADDRESS = "https://alice:s3cret@stored.example"
    }
}
