package com.byteapps.graffito

import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.junit.Rule
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_ffi.storageProbe
import uniffi.graffito_ffi.storageRoundTrip
import uniffi.graffito_ffi.testHooksEnabled

class BridgeRoundTripTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    @Test
    fun bridgeRoundTrip() {
        rule.onNodeWithTag("counterLabel").assertTextEquals("0")

        rule.onNodeWithTag("incrementButton").performClick()
        rule.waitUntil(10_000) { textOf("counterLabel") == "1" }
        rule.onNodeWithTag("counterLabel").assertTextEquals("1")

        // Standard BIP-39 test vector (public, holds no funds).
        rule.onNodeWithTag("importField").performTextInput(
            "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
        )
        rule.waitUntil(10_000) { textOf("formatLabel") == "mnemonic" }
        rule.onNodeWithTag("formatLabel").assertTextEquals("mnemonic")

        screenshot("bridge-roundtrip.png")
    }

    /**
     * Native-app storage equals what the Slint app (NativeActivity) uses:
     * the data dir is Context.getFilesDir(), the blob is kc-<account>.bin
     * inside it, the Keystore alias is graffito.<account>, and the plain
     * (non-gated) store path round-trips through the real Android keystore.
     */
    @Test
    fun storageMatchesSlintApp() {
        val ctx = InstrumentationRegistry.getInstrumentation().targetContext
        assertTrue("test build must have the test-hooks feature", testHooksEnabled())
        val probe = storageProbe()
        assertNotNull("storage_probe unavailable (test-hooks build?)", probe)
        assertEquals(ctx.filesDir.absolutePath, probe!!.dataDir)
        assertEquals(File(ctx.filesDir, "kc-bridge_probe.bin").path, probe.blobPath)
        assertEquals("graffito.bridge-probe", probe.keystoreAlias)
        assertTrue(storageRoundTrip("bridge-test-roundtrip"))
        // The hook refuses real accounts and must leave no blob behind.
        assertFalse(storageRoundTrip("identity-key"))
        assertFalse(File(ctx.filesDir, "kc-identity_key.bin").exists())
        assertFalse(File(ctx.filesDir, "kc-bridge_test_roundtrip.bin").exists())
    }

    private fun textOf(tag: String): String =
        rule.onNodeWithTag(tag).fetchSemanticsNode().config
            .getOrNull(SemanticsProperties.Text)
            ?.joinToString("") { it.text } ?: ""

    /** Written to the "additionalTestOutput" directory AGP pulls after the run. */
    private fun screenshot(name: String) {
        val bmp = rule.onRoot().captureToImage().asAndroidBitmap()
        val args = InstrumentationRegistry.getArguments()
        val dir = File(args.getString("additionalTestOutputDir") ?: return).apply { mkdirs() }
        File(dir, name).outputStream().use {
            bmp.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it)
        }
    }
}
