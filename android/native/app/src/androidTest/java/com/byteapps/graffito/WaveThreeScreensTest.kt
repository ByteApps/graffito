package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.filterToOne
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
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ContactsAction
import uniffi.graffito_shell.ModalsAction
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.SettingsAction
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

    @After fun tearDown() { scenario?.close() }

    private fun launch(fixture: String, route: Route? = null) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s ->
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
        n.performClick()
    }

    private fun tapText(text: String) {
        val n = rule.onNodeWithText(text)
        try { n.performScrollTo() } catch (e: AssertionError) { }
        n.performClick()
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size
    private fun onText(t: String) = rule.onAllNodesWithText(t).fetchSemanticsNodes().size

    /** Open the row titled [title] (a choice dialog) and pick [option]. */
    private fun choose(title: String, option: String, tag: String) {
        tapText(title)
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(hasTestTag(tag) and hasText(option)).fetchSemanticsNodes().isNotEmpty() }
        rule.onNode(hasTestTag(tag) and hasText(option)).performClick()
    }

    private fun textOf(tag: String): String = rule.onNodeWithTag(tag, useUnmergedTree = true).fetchSemanticsNode().config
        .getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""

    private fun editable(tag: String): String =
        rule.onNodeWithTag(tag).fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text ?: error("$tag has no editable text")

    // ---- settings ------------------------------------------------------------------------------

    @Test fun settingsIsASectionedListWithEveryRowDispatching() {
        launch("settings", Route.SETTINGS)
        assertEquals("a tab root: no back control", 0, count(Ids.NAV_BACK))
        for (h in listOf("Key and account", "Notes", "Connection", "General")) rule.onNode(hasText(h) and SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading)).performScrollTo().assertIsDisplayed()
        // Apple-only and Wallet-tab cards are not here.
        assertEquals(0, onText("iCloud backup"))
        assertEquals(0, onText("Sweep wallet"))
        assertEquals(0, onText("Separate spending wallet"))
        assertEquals("regtest", textOf(Ids.SETTINGS_NETWORK))

        // Key and account.
        val v = model.views.value!!
        rule.onNodeWithText(v.settings.settingsIdentity).performScrollTo().assertIsDisplayed()
        tap(Ids.OPEN_ACCOUNT_PICKER)
        tap(Ids.REVEAL_PUBLIC)
        tap(Ids.REVEAL_PRIVATE)
        tap(Ids.OPEN_PQ_KEYS)
        tap(Ids.OPEN_RESET_CONFIRM)
        waitDispatched(listOf(
            Action.Settings(SettingsAction.OpenAccountPicker),
            Action.Settings(SettingsAction.RevealPublic),
            Action.Settings(SettingsAction.RevealPrivate),
            Action.Settings(SettingsAction.OpenPqKeys),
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
        rule.onNode(hasTestTag(Ids.SET_NODE_PRESET) and hasText("Electrum server")).performClick()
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
        choose("Coin selection", "Consolidate", Ids.SET_COMPOSE_DEFAULT_COINS)
        waitInputs(listOf(ViewInput.ComposeDefaultCoins("consolidate")))
        waitDispatched(listOf(Action.Settings(SettingsAction.SetComposeDefaultCoins("consolidate"))))
        // The gift is a field: typing is an input, Done commits it.
        rule.onNodeWithTag(Ids.SET_COMPOSE_DEFAULT_GIFT).performScrollTo().performTextReplacement("500")
        waitInputs(listOf(ViewInput.ComposeDefaultGift("500")))
        rule.onNodeWithTag(Ids.SET_COMPOSE_DEFAULT_GIFT).performImeAction()
        waitDispatched(listOf(Action.Settings(SettingsAction.SetComposeDefaultGift("500"))))
        // Note size and locktime.
        choose("Note size limit", "80 compat", Ids.SET_CHUNK)
        waitInputs(listOf(ViewInput.ChunkCustom(false)))
        waitDispatched(listOf(Action.Settings(SettingsAction.SetChunk("80"))))
        choose("Transaction locktime", "Zero", Ids.SET_LOCKTIME)
        waitInputs(listOf(ViewInput.LocktimeMode("zero")))
        waitDispatched(listOf(Action.Settings(SettingsAction.SetLocktime("zero", "0"))))
    }

    @Test fun explorerCustomRowShowsItsFieldAndCommitsOnDone() {
        launch("settings", Route.SETTINGS)
        // Regtest has no preset: the only row is Custom, so its field shows.
        rule.onNodeWithTag(Ids.SET_EXPLORER_CUSTOM).performScrollTo().performTextReplacement("https://mempool.example")
        waitInputs(listOf(ViewInput.ExplorerCustomText("https://mempool.example")))
        rule.onNodeWithTag(Ids.SET_EXPLORER_CUSTOM).performImeAction()
        waitDispatched(listOf(Action.Settings(SettingsAction.SetExplorerCustom("https://mempool.example"))))
    }

    @Test fun customNodeRowHasAnEsploraUrlField() {
        launch("settings", Route.SETTINGS)
        // The fixture selects the last row, Custom.
        assertEquals("no Core fields on the Custom row", 0, count(Ids.NODE_PASS_FIELD))
        rule.onNodeWithTag(Ids.SET_NODE_CUSTOM).performScrollTo().performTextReplacement("https://esplora.example/api")
        waitInputs(listOf(ViewInput.NodeCustomText("https://esplora.example/api")))
        rule.onNodeWithTag(Ids.SET_NODE_CUSTOM).performImeAction()
        waitDispatched(listOf(Action.Settings(SettingsAction.SetNodeCustom("https://esplora.example/api"))))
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
        rule.onNodeWithContentDescription("Show password").performClick()
        assertEquals("fixture-not-a-password", editable(Ids.NODE_PASS_FIELD))
        rule.onNodeWithContentDescription("Hide password").performClick()
        assertFalse(editable(Ids.NODE_PASS_FIELD).contains("fixture-not-a-password"))
        var autofill = -1
        scenario!!.onActivity { autofill = it.window.decorView.rootView.importantForAutofill }
        assertEquals(android.view.View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS, autofill)
        // The health line is the shell's, with the warning in the same place.
        rule.onNodeWithTag(Ids.NODE_HEALTH).performScrollTo()
        assertEquals("connected · tip 4603 · no txindex (sender names on external notes won't resolve)", textOf(Ids.NODE_HEALTH))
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
        assertEquals("connected · electrs 0.10.9 · tip 4603", textOf(Ids.NODE_HEALTH))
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
        tap(Ids.RESET_IDENTITY)
        waitDispatched(listOf(Action.Modals(ModalsAction.ResetIdentity)))
        rule.onAllNodesWithTag(Ids.NAV_BACK).filterToOne(hasText("Cancel")).performClick()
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
        rule.onNodeWithText("PQ").assertIsDisplayed()
        // Self, a recent contact, a typed address and Scan.
        rule.onAllNodesWithTag(Ids.PICK_CONTACT)[0].performClick()
        tap(Ids.contactRow(0))
        rule.onNodeWithText("Taproot or SegWit address").performScrollTo().performTextReplacement("bcrt1qexamplefixtureaddress")
        waitInputs(listOf(ViewInput.ContactInput("bcrt1qexamplefixtureaddress")))
        tapText("Use this address")
        tap(Ids.CONTACT_SCAN)
        waitDispatched(listOf(
            Action.Contacts(ContactsAction.PickContact("self")),
            Action.Contacts(ContactsAction.PickContact(v.ui.contacts[0].address)),
            Action.Contacts(ContactsAction.PickContact("bcrt1qexamplefixtureaddress")),
            Action.Contacts(ContactsAction.ContactScan),
        ))
        // Each row's menu: Rename and Remove.
        rule.onAllNodesWithContentDescription("Contact options")[0].performScrollTo().performClick()
        tap(Ids.START_RENAME)
        rule.onAllNodesWithContentDescription("Contact options")[1].performScrollTo().performClick()
        tap(Ids.CONFIRM_REMOVE)
        waitDispatched(listOf(
            Action.Ui(UiAction.StartRename(v.ui.contacts[0].address, "Contact A", true)),
            Action.Contacts(ContactsAction.ConfirmRemove(v.ui.contacts[1].address, "")),
        ))
        rule.onNodeWithTag(Ids.NAV_BACK).performClick()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    @Test fun sweepPickerHasNoSelfRowAndSaysWhereTheWalletGoes() {
        launch("contacts-sweep", Route.CONTACTS)
        rule.onNodeWithText("Sweep to").assertIsDisplayed()
        assertEquals(0, onText("Note to yourself"))
        assertEquals(0, onText("Self — my notebook"))
        rule.onNodeWithText("The whole wallet, every notebook's coins, goes to this address in one transaction.").performScrollTo().assertIsDisplayed()
        rule.onNodeWithText("Taproot or SegWit address").performScrollTo().performTextReplacement("bcrt1qexamplefixtureaddress")
        rule.onNodeWithTag(Ids.PICK_CONTACT).performScrollTo().performClick()
        waitDispatched(listOf(Action.Contacts(ContactsAction.PickContact("bcrt1qexamplefixtureaddress"))))
    }

    @Test fun renameContactDialogSendsNameSavesAndCancels() {
        launch("modal-rename-address", Route.CONTACTS)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_RENAME_ADDRESS) == 1 }
        assertEquals("Contact A", editable(Ids.MODAL_RENAME_ADDRESS_FIELD))
        // A contact with no quantum key shows the field to set one.
        rule.onNodeWithText("Their quantum public key").assertIsDisplayed()
        rule.onNodeWithTag(Ids.MODAL_RENAME_ADDRESS_FIELD).performTextReplacement("Contact B")
        waitInputs(listOf(ViewInput.RenameInput("Contact B")))
        tap(Ids.SAVE_RENAME)
        waitDispatched(listOf(Action.Modals(ModalsAction.SaveRename("Contact B"))))
        tap(Ids.CANCEL_RENAME)
        waitDispatched(listOf(Action.Ui(UiAction.CancelRename)))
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
}
