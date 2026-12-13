package com.byteapps.graffito.ui

import android.app.Activity
import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext

// Fallback schemes for devices without dynamic colour (before Android 12): the stock Material
// baseline palette. Dynamic colour replaces them everywhere it exists.
private val LightScheme = lightColorScheme()
private val DarkScheme = darkColorScheme()

@Composable
fun graffitoColorScheme(dark: Boolean, dynamic: Boolean): ColorScheme {
    val ctx = LocalContext.current
    return when {
        dynamic && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ->
            if (dark) dynamicDarkColorScheme(ctx) else dynamicLightColorScheme(ctx)
        dark -> DarkScheme
        else -> LightScheme
    }
}

/** Material 3 Expressive theme (expressive motion scheme is its default). */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun GraffitoTheme(
    dark: Boolean = isSystemInDarkTheme(),
    dynamic: Boolean = true,
    content: @Composable () -> Unit,
) {
    SystemBarIcons(dark)
    MaterialExpressiveTheme(colorScheme = graffitoColorScheme(dark, dynamic), content = content)
}

/**
 * Status and navigation bar icons follow the app's own theme, not the
 * system's at launch: dark icons on the light scheme, light icons on the
 * dark one. Runs on every theme change.
 */
@Composable
private fun SystemBarIcons(dark: Boolean) {
    val view = LocalView.current
    if (view.isInEditMode) return
    SideEffect {
        val window = (view.context as? Activity)?.window ?: return@SideEffect
        val c = WindowCompat.getInsetsController(window, view)
        c.isAppearanceLightStatusBars = !dark
        c.isAppearanceLightNavigationBars = !dark
    }
}
