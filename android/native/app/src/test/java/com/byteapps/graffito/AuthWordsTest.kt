package com.byteapps.graffito

import com.byteapps.graffito.AndroidPlatformHost.AuthWords
import com.byteapps.graffito.AndroidPlatformHost.Companion.ASK_TO_UNLOCK_OFF_REASON
import com.byteapps.graffito.AndroidPlatformHost.Companion.UNLOCK_REASONS
import com.byteapps.graffito.AndroidPlatformHost.Companion.authWords
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

/** What the system prompt says for each reason the shell gives. */
class AuthWordsTest {
    @Test
    fun thePromptSaysWhatItIsFor() {
        for (r in UNLOCK_REASONS) assertEquals(AuthWords("Unlock Graffito", null), authWords(r))
        assertEquals(AuthWords("Turn off asking to unlock", null), authWords(ASK_TO_UNLOCK_OFF_REASON))
        assertEquals(AuthWords("Reveal secret", "reveal your keys"), authWords("reveal your keys"))
    }

    /** The reasons are copies: a text reworded in the shell alone would bring "Reveal secret" back. */
    @Test
    fun theReasonsAreTheShellsOwn() {
        val root = generateSequence(File("").absoluteFile) { it.parentFile }.first { File(it, "graffito-shell/src").isDirectory }
        fun constant(file: String, name: String) =
            Regex("""const $name: &str = "([^"]*)";""").find(File(root, file).readText())?.groupValues?.get(1)
        val unlock = setOf(constant("graffito-shell/src/app/boot_keys.rs", "BOOT_REASON"), constant("graffito-shell/src/copy.rs", "UNLOCK_REASON"))
        assertEquals(unlock, UNLOCK_REASONS)
        // The restore door passes its reason as a literal.
        val literals = Regex("""load_secret_gated\(KEYCHAIN_ACCOUNT, "([^"]*)"\)""")
            .findAll(File(root, "graffito-shell/src/app/boot_keys.rs").readText()).map { it.groupValues[1] }.toSet()
        assertEquals(emptySet<String>(), literals - UNLOCK_REASONS)
        assertEquals(constant("graffito-shell/src/copy.rs", "ASK_TO_UNLOCK_OFF_REASON"), ASK_TO_UNLOCK_OFF_REASON)
    }

    /** The shell's own reason for showing the keys, read from its source, keeps the reveal title and is the second line. */
    @Test
    fun theShellsRevealReasonSaysReveal() {
        val root = generateSequence(File("").absoluteFile) { it.parentFile }.first { File(it, "graffito-shell/src").isDirectory }
        val reasons = Regex("""reveal_secret\(KEYCHAIN_ACCOUNT, "([^"]*)"\)""")
            .findAll(File(root, "graffito-shell/src/app/screens/settings.rs").readText()).map { it.groupValues[1] }.toSet()
        assertEquals(setOf("reveal your keys"), reasons)
        for (r in reasons) assertEquals(AuthWords("Reveal secret", r), authWords(r))
    }
}
