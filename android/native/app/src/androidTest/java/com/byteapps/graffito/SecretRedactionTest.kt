package com.byteapps.graffito

import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Secret
import uniffi.graffito_shell.SecretList
import uniffi.graffito_shell.SecretQrMatrix

/**
 * Secrets print as "<redacted>" on the Kotlin side (docs/plans/native-ui-contracts.md,
 * "Secrets across the bridge"), and app sources never name the raw wire records.
 */
class SecretRedactionTest {
    @Test
    fun secretsPrintRedacted() {
        val app = GraffitoApp.newFixture("backup-words")
        val words: Secret = app.ui().backupWords
        assertTrue("fixture changed: update the test", words.reveal().startsWith("legal winner"))
        assertEquals("<redacted>", words.toString())
        assertEquals("<redacted>", "$words")
        val list: SecretList = RedactedSecretList(listOf("legal", "winner"))
        assertEquals("<redacted>", list.toString())
        assertEquals(2, list.size)
        val qr: SecretQrMatrix = RedactedSecretQr(2u, listOf(true, false, false, true))
        assertEquals("<redacted>", qr.toString())
    }

    /** Generated view data classes print their fields, so the redaction has to hold through them. */
    @Test
    fun viewsContainingSecretsPrintRedacted() {
        val app = GraffitoApp.newFixture("backup-words")
        for (text in listOf(app.ui().toString(), app.backupWords().toString(), app.modals().toString(), app.importKey().toString())) {
            assertFalse(text.contains("legal"))
            assertFalse(text.contains("winner"))
        }
        assertTrue(app.ui().toString().contains("<redacted>"))
    }

    /**
     * The generated wire records (SecretText, SecretTextList, SecretQrData) print their
     * contents. The build copies the app's own sources into the test APK's assets
     * (copyAppSourcesForContract in app/build.gradle.kts).
     */
    @Test
    fun appSourcesNeverNameTheRawWireTypes() {
        val assets = InstrumentationRegistry.getInstrumentation().context.assets
        val files = mutableListOf<String>()
        fun walk(dir: String) {
            for (n in assets.list(dir).orEmpty()) {
                val path = "$dir/$n"
                if (n.endsWith(".kt")) files += path else walk(path)
            }
        }
        walk("app-sources")
        assertTrue("no app sources in assets: ${files.size}", files.size >= 3)
        val raw = Regex("\\b(SecretText|SecretTextList|SecretQrData)\\b")
        for (f in files) {
            val text = assets.open(f).bufferedReader().use { it.readText() }
            assertFalse("$f names a raw wire secret type; use Secret/SecretList/SecretQrMatrix", raw.containsMatchIn(text))
        }
    }
}
