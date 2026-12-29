package com.byteapps.graffito.ui.screens

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** The texts of the Google backup screens that no view field carries are the shell's own, word for word. */
class GoogleBackupWordsTest {
    private val copy = generateSequence(File("").absoluteFile) { it.parentFile }.first { File(it, "graffito-shell/src").isDirectory }
        .let { File(it, "graffito-shell/src/copy.rs").readText() }

    private fun shells(name: String) =
        Regex("""const $name: &str =\s*"((?:[^"\\]|\\.)*)";""").find(copy)?.groupValues?.get(1)?.replace("\\\"", "\"")?.replace("\\n", "\n")

    @Test fun everyTextIsTheShellsConstantOfTheSameName() {
        val ours = GoogleBackupWords::class.java.declaredFields.filter { it.type == String::class.java }
        assertTrue("the texts are found: ${ours.size}", ours.size >= 15)
        for (f in ours) assertEquals(f.name, shells(f.name), f.get(null))
    }

    /** An erase that failed has the warning icon; one that runs, or that the owner did not confirm, has none. */
    @Test fun onlyAFailedEraseIsAWarning() {
        for (failed in listOf("ERASE_CHECK_TOO_LONG", "ERASE_NOT_STARTED")) assertTrue(failed, isFailedErase(shells(failed)!!))
        for (other in listOf("ERASE_CHECKING", "KEYS_NOT_ERASED")) assertFalse(other, isFailedErase(shells(other)!!))
        assertFalse(isFailedErase(""))
    }

    /** The hint under the account field is the second half of the shell's refusal. */
    @Test fun theAccountHintIsTheShellsToo() {
        assertTrue(shells("RESTORE_ACCOUNT_REFUSED")!!.endsWith(". $RESTORE_ACCOUNT_HINT"))
    }

    /** The shell gives a reason and no field, so a text nobody knows here still has a place. */
    @Test fun aRefusalGoesUnderWhatItIsAbout() {
        assertEquals(RestoreRefusal.NONE, restoreRefusal(""))
        assertEquals(RestoreRefusal.ACCOUNT, restoreRefusal(shells("RESTORE_ACCOUNT_REFUSED")!!))
        assertEquals(RestoreRefusal.NETWORK, restoreRefusal(shells("RESTORE_NETWORK_REFUSED")!!))
        assertEquals(RestoreRefusal.OTHER, restoreRefusal("A reason of a later version."))
    }
}
