package com.byteapps.graffito

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.unit.Density
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Route

/** Terms accept mode (the `terms-accept` fixture), composed directly. */
class TermsAcceptScreenshotsTest {
    @get:Rule val rule = createComposeRule()

    private data class Look(val dark: Boolean, val fontScale: Float)

    @Test
    fun acceptModeInLightDarkAndLargestFont() {
        val app = GraffitoApp.newFixture("terms-accept")
        val ui = app.ui()
        val info = app.info()
        val terms = app.terms()
        var look by mutableStateOf(Look(false, 1.0f))
        rule.setContent {
            val d = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(d.density, look.fontScale)) {
                GraffitoTheme(dark = look.dark) {
                    GraffitoContent(ScreenViews.of(app), {})
                }
            }
        }
        for ((variant, l) in listOf(
            "light" to Look(false, 1.0f),
            "dark" to Look(true, 1.0f),
            "largest-font" to Look(false, 2.0f),
        )) {
            look = l
            rule.waitForIdle()
            val bmp = rule.onNodeWithTag(Ids.screen(Route.TERMS)).captureToImage().asAndroidBitmap()
            assertTrue(bmp.width > 0)
            TestEnv.saveBitmap("terms-accept-$variant.png", bmp)
        }
    }
}
