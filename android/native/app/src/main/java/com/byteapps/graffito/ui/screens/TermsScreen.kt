package com.byteapps.graffito.ui.screens

import com.byteapps.graffito.ui.MainButton
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material3.Icon
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.TermsView

/**
 * Terms & disclaimer. Accept mode (first run): a full screen with the mark,
 * "Before you start", the disclaimer and the accept button, and no back
 * control. Otherwise (re-viewed from Settings): a pushed screen with a back
 * control and the disclaimer only. The wording outside the disclaimer is the
 * Slint screen's own.
 */
@Composable
fun TermsScreen(terms: TermsView, acceptMode: Boolean, onAccept: () -> Unit, onBack: () -> Unit) {
    if (!acceptMode) {
        ScreenScaffold(Route.TERMS, "Terms & disclaimer", onBack) { pad ->
            Text(
                terms.disclaimerBody,
                style = MaterialTheme.typography.bodyLarge,
                modifier = Modifier
                    .fillMaxSize()
                    .padding(pad)
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = screenMargin(), vertical = 12.dp),
            )
        }
        return
    }
    Surface(Modifier.fillMaxSize().testTag(Ids.screen(Route.TERMS))) {
        Column(Modifier.safeDrawingPadding().padding(horizontal = screenMargin(), vertical = 24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Column(
                Modifier.weight(1f).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Spacer(Modifier.height(48.dp))
                Icon(Icons.Filled.CheckCircle, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(48.dp))
                Text("Before you start", style = MaterialTheme.typography.displaySmall)
                Text(terms.disclaimerBody, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            // A divider above the pinned button shows that the text above it scrolls.
            androidx.compose.material3.HorizontalDivider()
            MainButton(
                onClick = onAccept,
                modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.TERMS_ACCEPT),
            ) { Text("I understand and accept") }
        }
    }
}
