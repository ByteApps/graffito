package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.SecureWindow
import java.util.concurrent.CopyOnWriteArrayList
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ImportKeyAction
import uniffi.graffito_shell.OnboardingAction
import uniffi.graffito_shell.OnboardingView

/**
 * What the import screen asks and sends while a saved key would be replaced, on views made by hand: the states a real
 * run passes through too fast to look at; and Quantum keys while the prompt before a replace or a remove is up. [ReplaceKeyRealModeTest] has the same on the real shell and key store.
 */
class ImportReplaceScreensTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<ComponentActivity>? = null
    private val state = mutableStateOf<ScreenViews?>(null)
    private val lockCheckUp = mutableStateOf(false)
    private val sent = CopyOnWriteArrayList<Action>()

    @After fun stop() { scenario?.close() }

    private fun fixture(name: String): ScreenViews = GraffitoApp.newFixture(name).let { ScreenViews.of(it).also { _ -> it.close() } }

    /** The import screen with a phrase that can be imported, and what Welcome's view says about the saved key. */
    private fun show(onboarding: OnboardingView): String {
        val views = fixture("import-key-valid").copy(onboarding = onboarding)
        launch(views, Ids.IMPORT_CONFIRM)
        return views.importKey.importText.reveal()
    }

    private fun launch(views: ScreenViews, ready: String) {
        state.value = views
        scenario = launchComposeAwaiting(
            rule, "the screen with $ready", readyTimeoutMs = WAIT_MS, ready = { count(ready) == 1 },
            content = { a ->
                a.setContent {
                    GraffitoTheme { state.value?.let { GraffitoContent(it, sent::add, secureWindow = SecureWindow(), lockCheckUp = lockCheckUp.value) } }
                }
            },
        )
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size
    private fun tap(tag: String) { rule.onNodeWithTag(tag).settledClick(rule) }
    private fun fieldText(): String = rule.onNodeWithTag(Ids.IMPORT_FIELD).fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text ?: ""
    /** Not the ones about the window flag, which every screen sends. */
    private fun keyActions() = sent.filter { it is Action.ImportKey || it is Action.Onboarding }
    private fun import(text: String) = Action.ImportKey(ImportKeyAction.ImportConfirm(RedactedSecret(text)))

    private fun question() {
        tap(Ids.IMPORT_CONFIRM)
        rule.waitUntil(WAIT_MS) { count(Ids.KEY_LOST_CONFIRM) == 1 }
        rule.waitForIdle()
    }

    @Test fun theQuestionComesFirstAndItsAnswerGoesBeforeTheImport() {
        val saved = fixture("onboarding-saved-key").onboarding
        val text = show(saved)
        question()
        for (t in listOf(saved.createReplaceTitle, saved.createReplaceWarning)) {
            assertTrue("the shell gives the words", t.isNotEmpty())
            rule.onNode(hasText(t) and hasAnyAncestor(hasTestTag(Ids.KEY_LOST_CONFIRM)), useUnmergedTree = true).assertExists()
        }
        assertEquals("the question sends nothing", emptyList<Action>(), keyActions())
        rule.onNode(hasTestTag(Ids.NAV_BACK) and hasAnyAncestor(hasTestTag(Ids.KEY_LOST_CONFIRM))).settledClick(rule)
        rule.waitUntil(WAIT_MS) { count(Ids.KEY_LOST_CONFIRM) == 0 }
        assertEquals("nor does Cancel", emptyList<Action>(), keyActions())
        assertTrue("which keeps the text", fieldText() == text)

        question()
        tap(Ids.KEY_LOST_CONFIRM_CREATE)
        rule.waitUntil(WAIT_MS) { keyActions().size >= 2 }
        rule.waitForIdle()
        assertEquals(listOf(Action.Onboarding(OnboardingAction.CreateAcknowledgeReplace), import(text)), keyActions())
        assertEquals("the question is closed", 0, count(Ids.KEY_LOST_CONFIRM))
    }

    /** Not known yet whether a key is saved: the shell takes no answer then, and says itself why it does not import. */
    @Test fun beforeTheBootCheckHasAnsweredNothingIsAsked() {
        val text = show(fixture("onboarding-saved-key").onboarding.copy(createGuardPending = true))
        tap(Ids.IMPORT_CONFIRM)
        rule.waitUntil(WAIT_MS) { keyActions().isNotEmpty() }
        assertEquals(listOf(import(text)), keyActions())
        assertEquals(0, count(Ids.KEY_LOST_CONFIRM))
    }

    @Test fun theQuantumKeyIsNotChangedByASecondTapWhileTheCheckIsUp() {
        val views = fixture("quantum-keys-has-key")
        launch(views.copy(quantumKeys = views.quantumKeys.copy(pqImportText = RedactedSecret("not a key"))), Ids.PQ_ADVANCED_TOGGLE)
        tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_KEY) == 1 }
        val controls = listOf(Ids.PQ_REMOVE_KEY, Ids.PQ_GENERATE, Ids.PQ_IMPORT_SUBMIT)
        for (up in listOf(false, true, false)) {
            lockCheckUp.value = up
            rule.waitForIdle()
            for (c in controls) rule.onNodeWithTag(c).run { if (up) assertIsNotEnabled() else assertIsEnabled() }
        }
        // The two questions, open when a check comes up.
        rule.onNodeWithTag(Ids.PQ_REMOVE_KEY).performScrollTo()
        tap(Ids.PQ_REMOVE_KEY)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_CONFIRM) == 1 }
        rule.onNodeWithTag(Ids.PQ_REMOVE_CONFIRM).assertIsEnabled()
        lockCheckUp.value = true
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.PQ_REMOVE_CONFIRM).assertIsNotEnabled()
        tap(Ids.PQ_REMOVE_CANCEL)
        state.value = fixture("modal-pq-replace-confirm")
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REPLACE_CONFIRM) == 1 }
        rule.onNodeWithTag(Ids.PQ_REPLACE_CONFIRM).assertIsNotEnabled()
        lockCheckUp.value = false
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.PQ_REPLACE_CONFIRM).assertIsEnabled()
    }

    /** Longer than [com.byteapps.graffito.ui.screens.ActionGuard]'s own limit, as a prompt can be. */
    @Test fun importIsDisabledForAsLongAsTheCheckIsUp() {
        show(fixture("onboarding-saved-key").onboarding)
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsEnabled()
        question()
        tap(Ids.KEY_LOST_CONFIRM_CREATE)
        lockCheckUp.value = true
        rule.waitForIdle()
        // The guard's limit runs on the test clock, which does not move by itself.
        rule.mainClock.advanceTimeBy(3_500)
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsNotEnabled()
        // The answer alone ends it, whatever it is and whether or not a line comes with it.
        lockCheckUp.value = false
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsEnabled()
    }
}
