package com.byteapps.graffito.ui

import com.byteapps.graffito.ui.screens.QuizFields
import com.byteapps.graffito.ui.screens.applySuggestion
import com.byteapps.graffito.ui.screens.wordColumns
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Contract 5, "Input sequence": a snapshot older than the field's latest input is ignored, a newer one wins. */
class InputSyncTest {
    @Test fun aSnapshotBelowTheLatestSentNumberIsIgnored() {
        val s = InputSync()
        s.onSent(5)
        assertNull(s.adopt(applied = 4, shell = "ab", shown = "abc"))
        assertNull("an equal value changes nothing", s.adopt(applied = 5, shell = "abc", shown = "abc"))
    }

    @Test fun aSnapshotAtOrAboveTheNumberAdoptsTheShellValueWhenItDiffers() {
        val s = InputSync()
        s.onSent(5)
        assertEquals("seed words", s.adopt(applied = 5, shell = "seed words", shown = "abc"))
        assertEquals("", s.adopt(applied = 9, shell = "", shown = "abc"))
    }

    @Test fun typedApplClearedAppleSubmittedAndTheShellClearsToEmpty() {
        val s = InputSync()
        var shown = ""
        var n = 0L
        fun type(t: String) { shown = t; n++; s.onSent(n) }
        type("appl"); type(""); type("apple")          // inputs 1, 2, 3
        // A stale snapshot (applied 2, holding "") predates input 3: the field keeps "apple".
        assertNull(s.adopt(2, "", shown))
        // Verify ran; the shell cleared the answer for the next question. The snapshot carries count 3.
        val adopted = s.adopt(3, "", shown)
        assertEquals("", adopted)
        shown = adopted!!
        assertEquals("", shown)
    }

    @Test fun aDeadAppNumberNeverLowersWhatWasSent() {
        val s = InputSync()
        s.onSent(7); s.onSent(0)
        assertEquals(7L, s.sent)
    }

    @Test fun quizFieldsJoinWithNewlineAndSplitBack() {
        val sent = mutableListOf<String>()
        var n = 0L
        val f = QuizFields(3, "") { sent += it; ++n }
        f.set(0, "legal"); f.set(2, "thank")
        assertEquals(listOf("legal\n\n", "legal\n\nthank"), sent)
        assertEquals(false, f.complete)
        f.set(1, "winner")
        assertEquals(true, f.complete)
        assertEquals("legal\nwinner\nthank", f.joined)
        // The shell clears the answer after Verify: the three fields empty out.
        f.onSnapshot(applied = n, shell = "")
        assertEquals(listOf("", "", ""), f.texts.toList())
        assertEquals(listOf("a", "", ""), QuizFields.split("a", 3))
    }

    @Test fun aQuizFieldNeverHoldsLineBreaksOrEdgeSpaces() {
        val sent = mutableListOf<String>()
        val f = QuizFields(3, "") { sent += it; sent.size.toLong() }
        // A paste of several words with line breaks stays in its field, as one line.
        f.set(0, " legal\nwinner\r\nthank ")
        assertEquals("legal winner thank", f.texts[0])
        assertEquals("legal winner thank\n\n", sent.last())
        // So the joined answer splits back into the same fields (after rotation or a shell echo).
        assertEquals(f.texts, QuizFields.split(f.joined, 3))
        assertEquals("a b", QuizFields.sanitize("a\nb"))
    }

    @Test fun aPhraseUnderTwelveWordsOfLettersIsIncomplete() {
        assertEquals(true, com.byteapps.graffito.ui.screens.isIncompletePhrase(""))
        assertEquals(true, com.byteapps.graffito.ui.screens.isIncompletePhrase("legal winner thank"))
        assertEquals(false, com.byteapps.graffito.ui.screens.isIncompletePhrase("one two three four five six seven eight nine ten eleven twelve"))
        assertEquals(false, com.byteapps.graffito.ui.screens.isIncompletePhrase("abandon 4"))
        assertEquals(false, com.byteapps.graffito.ui.screens.isIncompletePhrase("xprv9s21Za"))
    }

    @Test fun suggestionReplacesThePartialWord() {
        assertEquals("abandon ability ", applySuggestion("abandon abi", "ability"))
        assertEquals("abandon able ", applySuggestion("abandon ", "able"))
        assertEquals("able ", applySuggestion("", "able"))
    }

    @Test fun wordColumnsShrinkWithTheFont() {
        assertEquals(3, wordColumns(1.0f)); assertEquals(2, wordColumns(1.5f)); assertEquals(1, wordColumns(2.0f))
    }
}
