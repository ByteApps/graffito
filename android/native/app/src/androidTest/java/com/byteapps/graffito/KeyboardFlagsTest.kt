package com.byteapps.graffito

import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * What the soft keyboard is actually told about the secret fields: the EditorInfo the focused field
 * hands to the input method, read back from `dumpsys input_method` (the service keeps the
 * attributes of the client's current input connection). The values are written to the test log.
 */
class KeyboardFlagsTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null

    @After fun tearDown() { scenario?.close() }

    private class Attr(val inputType: Int, val imeOptions: Int, val privateImeOptions: String?)

    /** The EditorInfo of the field that has the input connection now. */
    private fun editorInfo(): Attr {
        var last: Attr? = null
        rule.waitUntil(10_000) {
            val lines = TestEnv.shell("dumpsys input_method").lines()
            // The service prints the client's current EditorInfo on the line after "curEditorInfo:".
            val at = lines.indexOfFirst { it.trim() == "curEditorInfo:" }
            val line = if (at >= 0) lines.getOrNull(at + 1) else null
            val type = line?.let { Regex("inputType=0x([0-9a-fA-F]+)").find(it)?.groupValues?.get(1)?.toLong(16)?.toInt() }
            val ime = line?.let { Regex("imeOptions=0x([0-9a-fA-F]+)").find(it)?.groupValues?.get(1)?.toLong(16)?.toInt() }
            val priv = line?.let { Regex("privateImeOptions=(\\S+)").find(it)?.groupValues?.get(1) }
            if (type != null && ime != null && type != 0) { last = Attr(type, ime, priv); true } else false
        }
        return last!!
    }

    private fun focus(tag: String) {
        rule.onNodeWithTag(tag).settledClick(rule)
        rule.onNodeWithTag(tag).performTextInput("a")
        rule.waitForIdle()
        Thread.sleep(800)
    }

    private fun check(name: String, a: Attr) {
        val variation = a.inputType and android.text.InputType.TYPE_MASK_VARIATION
        val cls = a.inputType and android.text.InputType.TYPE_MASK_CLASS
        val noSuggestions = a.inputType and android.text.InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS != 0
        TestEnv.record("EditorInfo[$name] inputType=0x${a.inputType.toString(16)} (class=$cls variation=0x${variation.toString(16)} noSuggestions=$noSuggestions autoCorrect=${a.inputType and android.text.InputType.TYPE_TEXT_FLAG_AUTO_CORRECT != 0}) imeOptions=0x${a.imeOptions.toString(16)} noPersonalizedLearning=${a.imeOptions and android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING != 0} privateImeOptions=${a.privateImeOptions}")
        assertEquals("$name: text class", android.text.InputType.TYPE_CLASS_TEXT, cls)
        assertTrue("$name: password variation (visible or not): 0x${variation.toString(16)}",
            variation == android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD || variation == android.text.InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD)
        assertTrue("$name: the explicit no-suggestions bit", noSuggestions)
        assertEquals("$name: no autocorrect", 0, a.inputType and android.text.InputType.TYPE_TEXT_FLAG_AUTO_CORRECT)
        assertNotEquals("$name: the keyboard is told not to learn from this field", 0, a.imeOptions and android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING)
    }

    private fun launch(fixture: String, waitFor: String) {
        scenario?.close()
        scenario = launchMainAwaiting(rule, TestEnv.intent(fixture), waitFor, "fixture '$fixture'")
    }

    @Test fun everySecretFieldTellsTheKeyboardNotToSuggestOrLearn() {
        launch("quiz", Ids.QUIZ_WORD_1)
        for (i in 1..3) { focus(Ids.quizWordField(i)); check("quiz word $i", editorInfo()) }
        launch("import-key", Ids.IMPORT_FIELD)
        focus(Ids.IMPORT_FIELD)
        check("import field", editorInfo())
        launch("note-locked", Ids.NOTE_PASSPHRASE)
        focus(Ids.NOTE_PASSPHRASE)
        check("note passphrase", editorInfo())
        launch("onboarding", Ids.MORE_OPTIONS)
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
        rule.onNodeWithTag(Ids.OWN_RANDOMNESS).settledClick(rule)
        rule.waitUntil(10_000) { rule.onAllNodesWithTagCount(Ids.RANDOMNESS_FIELD) > 0 }
        focus(Ids.RANDOMNESS_FIELD)
        check("randomness dialog", editorInfo())
        launch("nbk-write-password", Ids.NBK_NOTE_PASSWORD)
        for (field in listOf(Ids.NBK_NOTE_PASSWORD, Ids.NBK_NOTE_PASSWORD_AGAIN)) { focus(field); check(field, editorInfo()) }
        launch("nbk-add-contact-paste", Ids.NBK_CARD_TEXT)
        focus(Ids.NBK_CARD_TEXT); check("contact card", editorInfo())
        // Quantum keys, Advanced: the extra entropy for Generate and the private key to import.
        launch("quantum-keys-no-key", Ids.PQ_ADVANCED_TOGGLE)
        rule.onNodeWithTag(Ids.PQ_ADVANCED_TOGGLE).performScrollTo().settledClick(rule)
        rule.waitUntil(10_000) { rule.onAllNodesWithTagCount(Ids.PQ_EXTRA_FIELD) > 0 }
        for ((tag, name) in listOf(Ids.PQ_EXTRA_FIELD to "quantum extra entropy", Ids.PQ_IMPORT_FIELD to "quantum key import")) {
            rule.onNodeWithTag(tag).performScrollTo()
            focus(tag)
            check(name, editorInfo())
        }
    }

    private fun autofillFlag(root: android.view.View) = root.importantForAutofill

    /**
     * No secret field or screen is offered to autofill or a password manager: the window (and a dialog's own
     * window) is excluded from autofill, always, because nothing in the app is a form autofill could help with.
     */
    @Test fun theWindowsAreExcludedFromAutofill() {
        launch("import-key", Ids.IMPORT_FIELD)
        var activityFlag = -1
        scenario!!.onActivity { activityFlag = autofillFlag(it.window.decorView) }
        TestEnv.record("autofill: activity decor importantForAutofill=$activityFlag (NO_EXCLUDE_DESCENDANTS=${android.view.View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS})")
        assertEquals(android.view.View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS, activityFlag)
        focus(Ids.IMPORT_FIELD)
        // What the platform itself reports about an autofill session while the field has focus.
        val dump = TestEnv.shell("dumpsys autofill").lines()
        val sessions = dump.filter { it.contains("ession", ignoreCase = true) }.take(6)
        TestEnv.record("autofill: dumpsys autofill session lines while the import field has focus: ${sessions.joinToString(" | ") { it.trim() }}")
        assertTrue("no autofill session is open for a secret field: $sessions", sessions.none { it.contains("mSessions=1") || Regex("Sessions? \\(?[1-9]").containsMatchIn(it) })
        // The randomness dialog is a window of its own.
        launch("onboarding", Ids.MORE_OPTIONS)
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
        rule.onNodeWithTag(Ids.OWN_RANDOMNESS).settledClick(rule)
        rule.waitUntil(10_000) { rule.onAllNodesWithTagCount(Ids.RANDOMNESS_FIELD) > 0 }
        rule.waitForIdle()
        val dialogRoot = (rule.onNodeWithTag(Ids.RANDOMNESS_FIELD).fetchSemanticsNode().root as android.view.View).rootView
        TestEnv.record("autofill: randomness dialog root importantForAutofill=${dialogRoot.importantForAutofill}")
        assertEquals(android.view.View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS, dialogRoot.importantForAutofill)
    }

    private fun androidx.compose.ui.test.junit4.ComposeTestRule.onAllNodesWithTagCount(tag: String) =
        onAllNodesWithTag(tag).fetchSemanticsNodes().size
}
