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
import org.junit.Test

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
