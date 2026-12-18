package com.byteapps.graffito.ui

import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.RedactedSecretList
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_shell.ImportFeedbackKind
import uniffi.graffito_shell.ImportKeyView

/**
 * The autocomplete chips reveal the word being typed, so the generated
 * ImportKeyView data class must never print them (nor the typed text).
 */
class ImportKeyViewRedactionTest {
    @Test fun importKeyViewToStringDoesNotRevealSuggestionsOrText() {
        val v = ImportKeyView(
            importText = RedactedSecret("abandon zebr"),
            importFeedback = "",
            importFeedbackOk = false,
            importSuggestions = RedactedSecret("… zebra"),
            importReady = false,
            importFeedbackKind = ImportFeedbackKind.Empty,
            importNotice = "",
            importSuggestionWords = RedactedSecretList(listOf("zebra")),
        )
        assertEquals(listOf("zebra"), v.importSuggestionWords.reveal())
        val s = v.toString()
        assertFalse("ImportKeyView.toString leaks a suggestion: $s", s.contains("zebra"))
        assertFalse("ImportKeyView.toString leaks the typed text: $s", s.contains("abandon"))
        assertTrue("the fields are redacted, not missing: $s", s.contains("<redacted>"))
    }
}
