package com.byteapps.graffito

import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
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
        rule.onNodeWithTag(tag).performClick()
        rule.onNodeWithTag(tag).performTextInput("a")
        rule.waitForIdle()
        Thread.sleep(800)
    }

    private fun check(name: String, a: Attr) {
        val variation = a.inputType and android.text.InputType.TYPE_MASK_VARIATION
        val cls = a.inputType and android.text.InputType.TYPE_MASK_CLASS
        TestEnv.record("EditorInfo[$name] inputType=0x${a.inputType.toString(16)} (class=$cls variation=0x${variation.toString(16)} noSuggestions=${a.inputType and android.text.InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS != 0} autoCorrect=${a.inputType and android.text.InputType.TYPE_TEXT_FLAG_AUTO_CORRECT != 0}) imeOptions=0x${a.imeOptions.toString(16)} noPersonalizedLearning=${a.imeOptions and android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING != 0} privateImeOptions=${a.privateImeOptions}")
        assertEquals(android.text.InputType.TYPE_CLASS_TEXT, cls)
        assertTrue("password variation (visible or not): 0x${variation.toString(16)}",
            variation == android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD || variation == android.text.InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD)
        assertEquals("no autocorrect", 0, a.inputType and android.text.InputType.TYPE_TEXT_FLAG_AUTO_CORRECT)
        assertNotEquals("the keyboard is told not to learn from this field", 0, a.imeOptions and android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING)
    }

    @Test fun theQuizAndImportFieldsTellTheKeyboardNotToSuggestOrLearn() {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent("quiz"))
        rule.waitUntil(10_000) { rule.onAllNodesWithTagCount(Ids.QUIZ_WORD_1) > 0 }
        focus(Ids.QUIZ_WORD_1)
        check("quiz word", editorInfo())
        scenario!!.close()
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent("import-key"))
        rule.waitUntil(10_000) { rule.onAllNodesWithTagCount(Ids.IMPORT_FIELD) > 0 }
        focus(Ids.IMPORT_FIELD)
        check("import field", editorInfo())
    }

    private fun androidx.compose.ui.test.junit4.ComposeTestRule.onAllNodesWithTagCount(tag: String) =
        onAllNodesWithTag(tag).fetchSemanticsNodes().size
}
