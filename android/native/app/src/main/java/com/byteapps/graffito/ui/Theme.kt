package com.byteapps.graffito.ui

import android.app.Activity
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Typography
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat
import androidx.compose.ui.graphics.Color

// Fixed schemes (dynamic colour is off), generated once with @material/material-color-utilities 0.4.0:
// SchemeTonalSpot, source colour #F7931A, standard contrast. Success is the tonal palette of #248A3D, tones 40 and 80.
private val LightScheme = lightColorScheme(
    primary = Color(0xFF86521A),
    onPrimary = Color(0xFFFFFFFF),
    primaryContainer = Color(0xFFFFDCBF),
    onPrimaryContainer = Color(0xFF6A3B02),
    inversePrimary = Color(0xFFFEB876),
    secondary = Color(0xFF735943),
    onSecondary = Color(0xFFFFFFFF),
    secondaryContainer = Color(0xFFFFDCBF),
    onSecondaryContainer = Color(0xFF59422D),
    tertiary = Color(0xFF596239),
    onTertiary = Color(0xFFFFFFFF),
    tertiaryContainer = Color(0xFFDDE8B3),
    onTertiaryContainer = Color(0xFF424A23),
    background = Color(0xFFFFF8F5),
    onBackground = Color(0xFF221A14),
    surface = Color(0xFFFFF8F5),
    onSurface = Color(0xFF221A14),
    surfaceVariant = Color(0xFFF2DFD1),
    onSurfaceVariant = Color(0xFF51443A),
    surfaceTint = Color(0xFF86521A),
    inverseSurface = Color(0xFF372F28),
    inverseOnSurface = Color(0xFFFDEEE3),
    error = Color(0xFFBA1A1A),
    onError = Color(0xFFFFFFFF),
    errorContainer = Color(0xFFFFDAD6),
    onErrorContainer = Color(0xFF93000A),
    outline = Color(0xFF837469),
    outlineVariant = Color(0xFFD5C3B6),
    scrim = Color(0xFF000000),
    surfaceBright = Color(0xFFFFF8F5),
    surfaceDim = Color(0xFFE6D7CD),
    surfaceContainer = Color(0xFFFBEBE0),
    surfaceContainerHigh = Color(0xFFF5E5DB),
    surfaceContainerHighest = Color(0xFFEFE0D5),
    surfaceContainerLow = Color(0xFFFFF1E8),
    surfaceContainerLowest = Color(0xFFFFFFFF),
    primaryFixed = Color(0xFFFFDCBF),
    primaryFixedDim = Color(0xFFFEB876),
    onPrimaryFixed = Color(0xFF2D1600),
    onPrimaryFixedVariant = Color(0xFF6A3B02),
    secondaryFixed = Color(0xFFFFDCBF),
    secondaryFixedDim = Color(0xFFE2C0A4),
    onSecondaryFixed = Color(0xFF291806),
    onSecondaryFixedVariant = Color(0xFF59422D),
    tertiaryFixed = Color(0xFFDDE8B3),
    tertiaryFixedDim = Color(0xFFC1CC99),
    onTertiaryFixed = Color(0xFF171E00),
    onTertiaryFixedVariant = Color(0xFF424A23),
)
private val DarkScheme = darkColorScheme(
    primary = Color(0xFFFEB876),
    onPrimary = Color(0xFF4B2800),
    primaryContainer = Color(0xFF6A3B02),
    onPrimaryContainer = Color(0xFFFFDCBF),
    inversePrimary = Color(0xFF86521A),
    secondary = Color(0xFFE2C0A4),
    onSecondary = Color(0xFF412C18),
    secondaryContainer = Color(0xFF59422D),
    onSecondaryContainer = Color(0xFFFFDCBF),
    tertiary = Color(0xFFC1CC99),
    onTertiary = Color(0xFF2C340F),
    tertiaryContainer = Color(0xFF424A23),
    onTertiaryContainer = Color(0xFFDDE8B3),
    background = Color(0xFF19120C),
    onBackground = Color(0xFFEFE0D5),
    surface = Color(0xFF19120C),
    onSurface = Color(0xFFEFE0D5),
    surfaceVariant = Color(0xFF51443A),
    onSurfaceVariant = Color(0xFFD5C3B6),
    surfaceTint = Color(0xFFFEB876),
    inverseSurface = Color(0xFFEFE0D5),
    inverseOnSurface = Color(0xFF372F28),
    error = Color(0xFFFFB4AB),
    onError = Color(0xFF690005),
    errorContainer = Color(0xFF93000A),
    onErrorContainer = Color(0xFFFFDAD6),
    outline = Color(0xFF9E8E81),
    outlineVariant = Color(0xFF51443A),
    scrim = Color(0xFF000000),
    surfaceBright = Color(0xFF403730),
    surfaceDim = Color(0xFF19120C),
    surfaceContainer = Color(0xFF261E18),
    surfaceContainerHigh = Color(0xFF312822),
    surfaceContainerHighest = Color(0xFF3C332C),
    surfaceContainerLow = Color(0xFF221A14),
    surfaceContainerLowest = Color(0xFF130D07),
    primaryFixed = Color(0xFFFFDCBF),
    primaryFixedDim = Color(0xFFFEB876),
    onPrimaryFixed = Color(0xFF2D1600),
    onPrimaryFixedVariant = Color(0xFF6A3B02),
    secondaryFixed = Color(0xFFFFDCBF),
    secondaryFixedDim = Color(0xFFE2C0A4),
    onSecondaryFixed = Color(0xFF291806),
    onSecondaryFixedVariant = Color(0xFF59422D),
    tertiaryFixed = Color(0xFFDDE8B3),
    tertiaryFixedDim = Color(0xFFC1CC99),
    onTertiaryFixed = Color(0xFF171E00),
    onTertiaryFixedVariant = Color(0xFF424A23),
)

private val LightSuccess = Color(0xFF006E28)
private val DarkSuccess = Color(0xFF79DC84)
private val LocalSuccess = staticCompositionLocalOf { LightSuccess }

/** "A check passed": for the check icon only, the words keep the label colour. */
val successColor: Color
    @Composable @ReadOnlyComposable get() = LocalSuccess.current

/** The note's text where it is read. */
val Typography.noteReading: TextStyle get() = bodyLarge.copy(fontSize = 20.sp, lineHeight = 30.sp)

/** An address or key shown whole, monospaced, with room between its lines. */
val Typography.addressLine: TextStyle get() = bodyMedium.copy(fontFamily = FontFamily.Monospace, lineHeight = 22.sp)

// The brand pair marks the main action and nothing else, so it stays private to the helpers below.
private val BrandFill = Color(0xFFF7931A)
private val BrandLabel = Color(0xFF000000)

/** A screen's one main action. Disabled keeps Material's own colours. */
@Composable
fun MainButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    contentPadding: PaddingValues = ButtonDefaults.ContentPadding,
    content: @Composable RowScope.() -> Unit,
) {
    Button(
        onClick = onClick, modifier = modifier, enabled = enabled, contentPadding = contentPadding,
        colors = ButtonDefaults.buttonColors(containerColor = BrandFill, contentColor = BrandLabel), content = content,
    )
}

/** The floating action button of a screen whose main action is create. */
@Composable
fun MainFab(onClick: () -> Unit, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    FloatingActionButton(onClick = onClick, modifier = modifier, containerColor = BrandFill, contentColor = BrandLabel, content = content)
}

/** [MainFab] with a label. */
@Composable
fun MainExtendedFab(onClick: () -> Unit, icon: @Composable () -> Unit, text: @Composable () -> Unit, expanded: Boolean, modifier: Modifier = Modifier) {
    ExtendedFloatingActionButton(
        onClick = onClick, icon = icon, text = text, expanded = expanded, modifier = modifier,
        containerColor = BrandFill, contentColor = BrandLabel,
    )
}

/** Material 3 Expressive theme (expressive motion scheme is its default). */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun GraffitoTheme(
    dark: Boolean = isSystemInDarkTheme(),
    content: @Composable () -> Unit,
) {
    SystemBarIcons(dark)
    CompositionLocalProvider(LocalSuccess provides if (dark) DarkSuccess else LightSuccess) {
        MaterialExpressiveTheme(colorScheme = if (dark) DarkScheme else LightScheme, content = content)
    }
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
