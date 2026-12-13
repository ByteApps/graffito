package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Info
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.QrCode
import com.byteapps.graffito.ui.ScreenScaffold
import uniffi.graffito_shell.PublicKeysView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiView

/**
 * Public keys: watch-only-safe values (xpub, descriptor, ...), each a
 * [ListItem] that expands to the value, its QR (drawn from the module matrix),
 * Copy and Share. Public keys are not secret, so the rows are plain strings and the
 * expansion may sit in saved state, keyed by the row's label (not its position). The contract
 * has no field to write a row's expansion back, so it is local (the shell's initial `expanded`
 * seeds it). Tapping a QR opens the shell's zoom (`QrZoomOpen`); [onZoom] gets the tapped row's label so
 * the zoom dialog shows that row's code.
 */
@Composable
fun PublicKeysScreen(
    ui: UiView, view: PublicKeysView, onCopy: (String) -> Unit, onShare: (String) -> Unit, onZoom: (String) -> Unit, onBack: () -> Unit,
) {
    ScreenScaffold(Route.PUBLIC_KEYS, "Public keys", onBack) { pad ->
        ScreenColumn(pad, horizontal = 16.dp) {
            Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.secondaryContainer, contentColor = MaterialTheme.colorScheme.onSecondaryContainer)) {
                androidx.compose.foundation.layout.Row(Modifier.padding(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Icon(Icons.Filled.Info, contentDescription = null)
                    Text(
                        "These keys can't spend your funds or read private notes, but they reveal every address and its history. Share only with someone you trust.",
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
            if (ui.revealFingerprint.isNotEmpty()) {
                Text(fingerprintLine(ui.revealFingerprint), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (ui.revealPublicHint.isNotEmpty()) Text(ui.revealPublicHint, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
            view.revealPublicRows.forEach { row -> androidx.compose.runtime.key(row.label) {
                // Keyed by label: a row that moves or a list that grows keeps its own open or closed state.
                var open by rememberSaveable(row.label) { mutableStateOf(row.expanded) }
                Column {
                    ListItem(
                        headlineContent = { Text(row.label, style = MaterialTheme.typography.titleMedium) },
                        trailingContent = {
                            Icon(if (open) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown, contentDescription = if (open) "Collapse" else "Expand")
                        },
                        modifier = Modifier.heightIn(min = 56.dp).clickable { open = !open },
                    )
                    if (open) Column(Modifier.padding(vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                        OutlinedCard(Modifier.fillMaxWidth()) {
                            SelectionContainer {
                                MonoText(row.value, Modifier.padding(12.dp).testTag(Ids.PUBLIC_KEY_VALUE))
                            }
                        }
                        QrCode(row.qr, 248.dp, Modifier.clickable { onZoom(row.label) }, description = "QR code of ${row.label}. Tap to enlarge.")
                        androidx.compose.foundation.layout.Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            FilledTonalButton(onClick = { onCopy(row.value) }, modifier = Modifier.weight(1f).heightIn(min = 48.dp).testTag(Ids.COPY_VALUE)) { Text("Copy") }
                            Button(onClick = { onShare(row.value) }, modifier = Modifier.weight(1f).heightIn(min = 48.dp)) { Text("Share") }
                        }
                    }
                    HorizontalDivider()
                }
            } }
        }
    }
}

/** "73c5da0a . account 0" -> "Key fingerprint 73c5da0a . Account 0". */
fun fingerprintLine(raw: String): String {
    val fp = raw.substringBefore(" · ")
    val rest = raw.substringAfter(" · ", "")
    return "Key fingerprint $fp" + if (rest.isNotEmpty()) " · ${rest.replaceFirstChar { it.uppercase() }}" else ""
}
