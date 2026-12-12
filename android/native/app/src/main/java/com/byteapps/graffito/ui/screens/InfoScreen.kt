package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.ui.ScreenScaffold
import uniffi.graffito_shell.InfoView
import uniffi.graffito_shell.Route

/**
 * About & help (shell route `Info`), pushed from Settings. Title and body
 * come from the view. `infoShowSlint` gates the Slint attribution widget of
 * the Slint app; this app links no Slint, so there is nothing to attribute
 * and the flag is deliberately not rendered (see android/native/README.md).
 */
@Composable
fun InfoScreen(info: InfoView, onBack: () -> Unit) {
    ScreenScaffold(Route.INFO, info.infoTitle, onBack) { pad ->
        Text(
            info.infoBody,
            style = MaterialTheme.typography.bodyLarge,
            modifier = Modifier
                .fillMaxSize()
                .padding(pad)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp, vertical = 12.dp),
        )
    }
}
