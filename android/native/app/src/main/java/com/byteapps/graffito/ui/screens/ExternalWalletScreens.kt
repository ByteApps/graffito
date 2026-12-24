package com.byteapps.graffito.ui.screens

import com.byteapps.graffito.ui.successColor
import com.byteapps.graffito.ui.MainButton
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.QrCode
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.ShellTextField
import com.byteapps.graffito.ui.rememberShellField
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ExportPsbtAction
import uniffi.graffito_shell.ExportPsbtView
import uniffi.graffito_shell.FundingWalletRow
import uniffi.graffito_shell.FundingWalletScreenAction
import uniffi.graffito_shell.FundingWalletScreenView
import uniffi.graffito_shell.FundingWalletsAction
import uniffi.graffito_shell.ImportSignedPsbtAction
import uniffi.graffito_shell.ModalsView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.UiView
import uniffi.graffito_shell.ViewInput

/** A status that reports progress or success, not a failure: shown in the neutral colour. */
private fun isProgress(status: String): Boolean =
    status.startsWith("scanning") || status.startsWith("saved") || status.startsWith("broadcast ")

/** The status line, error-coloured only when it reports a problem. */
@Composable
private fun WalletStatus(status: String, modifier: Modifier = Modifier) {
    if (status.isEmpty()) return
    if (isProgress(status)) {
        Text(status, modifier.fillMaxWidth().testTag(Ids.STATUS), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    } else {
        StatusLine(status, modifier)
    }
}

/** "taproot · 220,000 sats · 2 coins" as a sentence-case line; an unscanned wallet says what to do. */
internal fun walletMetaLine(meta: String): String {
    val parts = meta.split(" · ")
    val kind = parts.firstOrNull().orEmpty().replaceFirstChar { it.uppercase() }
    if (parts.any { it.contains("tap to scan") }) return "$kind · not checked yet"
    return (listOf(kind) + parts.drop(1)).joinToString(" · ")
}

// ------------------------------------------------------------------------ list

/**
 * The wallets whose coins can pay for a note but whose keys stay on another device. A row opens that wallet for
 * the note being written (the shell scans it and returns to Compose); the row's menu refreshes, renames or
 * removes it. Adding one is the pinned primary action.
 */
@Composable
fun FundingWalletsScreen(ui: UiView, dispatch: (Action) -> Unit, onBack: () -> Unit) {
    var removing by remember { mutableStateOf<FundingWalletRow?>(null) }
    ScreenScaffold(
        Route.FUNDING_WALLETS, "External wallets", onBack,
        bottomBar = {
            PinnedBar {
                Column(Modifier.padding(horizontal = screenMargin(), vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    WalletStatus(ui.status)
                    MainButton(
                        onClick = { dispatch(Action.FundingWallets(FundingWalletsAction.AddFundingWallet)) },
                        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.FUNDING_ADD),
                    ) {
                        Icon(Icons.Filled.Add, contentDescription = null, Modifier.size(18.dp))
                        Text("Add external wallet", Modifier.padding(start = 8.dp))
                    }
                }
            }
        },
    ) { pad ->
        ScreenColumn(pad, ime = false) {
            Text(
                "A wallet that signs on another device. Its coins can pay for a note; the other device signs, and this app never holds its keys.",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (ui.fundingWallets.isEmpty()) {
                OutlinedCard(Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text("No external wallets yet", style = MaterialTheme.typography.titleMedium)
                        Text(
                            "Add one with an account key (xpub) or a descriptor exported from your other wallet.",
                            style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
            for (fw in ui.fundingWallets) androidx.compose.runtime.key(fw.id) { WalletRow(fw, dispatch) { removing = it } }
        }
    }
    removing?.let { fw ->
        AlertDialog(
            onDismissRequest = { removing = null },
            title = { Text("Remove ${fw.label}?") },
            text = { Text("The app forgets this wallet. Its coins are not touched, and you can add it again.") },
            confirmButton = {
                TextButton(
                    onClick = { removing = null; dispatch(Action.FundingWallets(FundingWalletsAction.RemoveFundingWallet(fw.id))) },
                    modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.FUNDING_REMOVE),
                ) { Text("Remove", color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { removing = null }, modifier = Modifier.heightIn(min = 48.dp)) { Text("Cancel") } },
        )
    }
}

@Composable
private fun WalletRow(fw: FundingWalletRow, dispatch: (Action) -> Unit, onRemove: (FundingWalletRow) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    OutlinedCard(Modifier.fillMaxWidth()) {
        ListItem(
            headlineContent = { Text(fw.label, style = MaterialTheme.typography.titleMedium) },
            supportingContent = {
                Column {
                    Text(walletMetaLine(fw.meta))
                    Text(if (fw.active) "Paying the note you are writing" else "Signs on another device", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
            trailingContent = {
                Box {
                    IconButton(onClick = { menu = true }, modifier = Modifier.heightIn(min = 48.dp)) {
                        Icon(Icons.Filled.MoreVert, contentDescription = "Options for ${fw.label}")
                    }
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        DropdownMenuItem(
                            text = { Text(if (fw.busy) "Scanning…" else "Refresh balance") }, enabled = !fw.busy, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.FUNDING_REFRESH_WALLET),
                            onClick = { menu = false; dispatch(Action.FundingWallets(FundingWalletsAction.RefreshFundingWallet(fw.id))) },
                        )
                        DropdownMenuItem(
                            text = { Text("Rename") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.FUNDING_RENAME),
                            onClick = { menu = false; dispatch(Action.FundingWallets(FundingWalletsAction.FundRenameStart(fw.id, fw.label))) },
                        )
                        DropdownMenuItem(
                            text = { Text("Remove", color = MaterialTheme.colorScheme.error) }, modifier = Modifier.heightIn(min = 48.dp),
                            onClick = { menu = false; onRemove(fw) },
                        )
                    }
                }
            },
            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
            modifier = Modifier.heightIn(min = 72.dp)
                .clickable(onClickLabel = "Pay a note from ${fw.label}") { dispatch(Action.FundingWallets(FundingWalletsAction.UseFundingWallet(fw.id))) }
                .testTag(Ids.fundingWalletRow(fw.id)),
        )
    }
}

/** Rename an external wallet (Modal.FUND_RENAME): one field, Save and Cancel. Dismiss is Cancel. */
@Composable
fun FundRenameDialog(modals: ModalsView, onInput: (String) -> Long, onSave: (String) -> Unit, onCancel: () -> Unit) {
    val field = rememberShellField(modals.fundRenameInput, ViewSection.MODALS, onInput)
    AlertDialog(
        onDismissRequest = onCancel,
        modifier = Modifier.testTag(Ids.MODAL_FUND_RENAME),
        title = { Text("Rename wallet") },
        text = {
            com.byteapps.graffito.ui.ExcludeFromAutofill()
            ShellTextField(
                state = field, singleLine = true, label = "Name",
                modifier = Modifier.testTag(Ids.MODAL_FUND_RENAME_FIELD),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { onSave(field.text) }),
            )
        },
        confirmButton = { TextButton(onClick = { onSave(field.text) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.FUND_RENAME_SAVE)) { Text("Save") } },
        dismissButton = { TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.FUND_RENAME_CANCEL)) { Text("Cancel") } },
    )
}

// ------------------------------------------------------------------------- add

/**
 * Add one external wallet: paste (or open a file with) its account key, a key with its origin, or a `tr(…)`
 * descriptor. The shell checks the entry as it is typed and says what it found, with the first address to compare
 * against the other wallet. Saving also opens the wallet for the note being written.
 */
@Composable
fun FundingWalletScreen(ui: UiView, view: FundingWalletScreenView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, onBack: () -> Unit) {
    val field = rememberShellField(view.fundingDescriptor, ViewSection.FUNDING_WALLET_SCREEN) { t ->
        val n = input(ViewInput.FundingDescriptor(t))
        dispatch(Action.FundingWalletScreen(FundingWalletScreenAction.FundingChanged(t)))
        n
    }
    val blank = view.fundingDescriptor.isBlank() && field.text.isBlank()
    val entered = field.text.isNotBlank()
    val valid = view.fundingValid && entered
    // The first scan runs off the shell thread; Save waits for it.
    val busy = view.fundingBusy
    // The shell's verdict without its own "first address …" part: the card below shows that address in full.
    val firstLine = view.fundingFeedback.substringBefore('\n').split(" · ").filterNot { it.startsWith("first address") }.joinToString(" · ")
    val address = view.fundingFeedback.substringAfter('\n', "").trim()
    ScreenScaffold(
        Route.FUNDING_WALLET, "Add external wallet", onBack,
        bottomBar = {
            PinnedBar {
                Column(Modifier.padding(horizontal = screenMargin(), vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    WalletStatus(ui.status)
                    MainButton(
                        onClick = { dispatch(Action.FundingWalletScreen(FundingWalletScreenAction.FundingUse)) },
                        enabled = valid && !busy,
                        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.FUNDING_SAVE),
                    ) { Text("Save and use this wallet") }
                    if (!valid) {
                        Text(
                            if (blank) "Paste or open a wallet export to continue." else "This entry is not a wallet yet: fix it above to continue.",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    TextButton(onClick = onBack, modifier = Modifier.heightIn(min = 48.dp)) { Text("Cancel") }
                }
            }
        },
    ) { pad ->
        ScreenColumn(pad, ime = false) {
            Text(
                "Paste an account key (xpub), a key with its origin, or a descriptor starting tr(. Only public keys are stored: spending always happens on your other device.",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            ShellTextField(
                state = field, modifier = Modifier.testTag(Ids.FUNDING_DESCRIPTOR_FIELD),
                label = "Account key or descriptor", minLines = 2,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Ascii, autoCorrectEnabled = false),
                isError = entered && !view.fundingValid && view.fundingFeedback.isNotEmpty(),
                supportingText = {
                    if (entered && view.fundingFeedback.isNotEmpty() && !view.fundingValid) Text(view.fundingFeedback)
                },
            )
            if (valid && firstLine.isNotEmpty()) {
                OutlinedCardNote {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Filled.CheckCircle, contentDescription = null, Modifier.size(20.dp), tint = successColor)
                        Text(firstLine, style = MaterialTheme.typography.bodyMedium)
                    }
                    if (address.isNotEmpty()) {
                        Text("First address, to compare with your other wallet", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        SelectionContainer { MonoText(address.chunked(4).joinToString(" "), style = MaterialTheme.typography.bodySmall) }
                    }
                }
            }
            OutlinedButton(
                onClick = { dispatch(Action.FundingWalletScreen(FundingWalletScreenAction.FundingScan)) },
                modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.FUNDING_SCAN),
            ) {
                androidx.compose.material3.Icon(com.byteapps.graffito.ui.QrScannerIcon, contentDescription = null)
                Text("Scan QR code", Modifier.padding(start = 8.dp))
            }
            OutlinedButton(
                onClick = { dispatch(Action.FundingWalletScreen(FundingWalletScreenAction.FundingFile)) },
                modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.FUNDING_FILE),
            ) { Text("Open a wallet export file…") }
        }
    }
}

@Composable
private fun OutlinedCardNote(content: @Composable () -> Unit) {
    OutlinedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) { content() }
    }
}

// ----------------------------------------------------------------------- export

/**
 * The unsigned transaction, to be signed on another device. A QR code when it fits in one frame (the shell
 * draws only the first frame of an animated code, so a longer one is moved by Copy, Share or a file instead),
 * the PSBT text behind a disclosure. The pinned action says the signed copy is ready to bring back.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ExportPsbtScreen(ui: UiView, view: ExportPsbtView, dispatch: (Action) -> Unit, onShare: (String) -> Unit, onBack: () -> Unit) {
    var showText by remember { mutableStateOf(false) }
    val oneFrame = view.psbtFrameLabel.isEmpty() || view.psbtFrameLabel.trim().endsWith("/ 1")
    ScreenScaffold(
        Route.EXPORT_PSBT, "Sign on another device", onBack,
        bottomBar = {
            PinnedBar {
                Column(Modifier.padding(horizontal = screenMargin(), vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    WalletStatus(ui.status)
                    MainButton(
                        onClick = { dispatch(Action.ExportPsbt(ExportPsbtAction.PSBT_GOTO_IMPORT)) },
                        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.PSBT_GOTO_IMPORT),
                    ) { Text("I have the signed copy") }
                    Text(
                        "Sign it on your other device first. Nothing is sent until you review it here.",
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        },
    ) { pad ->
        ScreenColumn(pad, ime = false) {
            Text(
                "Your note is built and waiting for a signature. Open this transaction in the wallet that holds the funds, check what it pays, and sign it.",
                style = MaterialTheme.typography.bodyMedium,
            )
            if (view.psbtCostLine.isNotEmpty()) {
                OutlinedCardNote {
                    // The fee first, in words; the rest of the shell's summary (inputs, size, …) below it, smaller.
                    val parts = view.psbtCostLine.split(" · ")
                    val fee = parts.firstOrNull { Regex("^fee \\d+ sats$").matches(it) }
                    if (fee != null) {
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            Text("Network fee", Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text(sweepCostText(fee.removePrefix("fee ")), style = MaterialTheme.typography.titleMedium)
                        }
                        val rest = parts.filter { it != fee }
                        if (rest.isNotEmpty()) Text(rest.joinToString(" · ").replaceFirstChar { it.uppercase() }, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    } else {
                        Text(view.psbtCostLine.replaceFirstChar { it.uppercase() }, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }
            if (oneFrame) {
                Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                    QrCode(view.psbtQr, 248.dp, description = "QR code of the unsigned transaction")
                }
            } else {
                OutlinedCardNote {
                    Text("Too large for one QR code (${view.psbtFrameLabel})", style = MaterialTheme.typography.titleSmall)
                    Text("Copy it, share it, or save it as a file and open that file in your other wallet.", style = MaterialTheme.typography.bodyMedium)
                }
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                FilledTonalButton(onClick = { dispatch(Action.Ui(UiAction.PsbtCopy)) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.PSBT_COPY)) { Text("Copy") }
                FilledTonalButton(
                    onClick = { onShare(view.psbtBase64) }, enabled = view.psbtBase64.isNotEmpty(),
                    modifier = Modifier.heightIn(min = 48.dp),
                ) { Text("Share") }
                FilledTonalButton(onClick = { dispatch(Action.ExportPsbt(ExportPsbtAction.PSBT_SAVE)) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.PSBT_SAVE)) { Text("Save as file") }
            }
            if (view.psbtBase64.isNotEmpty()) {
                OutlinedCard(Modifier.fillMaxWidth()) {
                    ListItem(
                        headlineContent = { Text("Transaction text") },
                        trailingContent = {
                            Icon(
                                if (showText) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown,
                                contentDescription = if (showText) "Hide the text" else "Show the text",
                            )
                        },
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        modifier = Modifier.heightIn(min = 56.dp).clickable { showText = !showText },
                    )
                    if (showText) {
                        SelectionContainer {
                            MonoText(view.psbtBase64, Modifier.padding(start = 16.dp, end = 16.dp, bottom = 16.dp).testTag(Ids.PSBT_BASE64))
                        }
                    }
                }
            }
        }
    }
}

// ----------------------------------------------------------------------- import

/**
 * Bring the signed copy back: paste its text, or open its file. The shell checks it is the transaction this app
 * built and then shows the Review screen, where nothing is sent until the explicit button.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ImportSignedPsbtScreen(ui: UiView, dispatch: (Action) -> Unit, onBack: () -> Unit) {
    // The text is the field's own: the shell has no view of it, a load is one action carrying it.
    var text by remember { mutableStateOf("") }
    val context = LocalContext.current
    val entered = text.isNotBlank()
    ScreenScaffold(
        Route.IMPORT_SIGNED_PSBT, "Signed copy", onBack,
        bottomBar = {
            PinnedBar {
                Column(Modifier.padding(horizontal = screenMargin(), vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    WalletStatus(ui.status)
                    MainButton(
                        onClick = { dispatch(Action.Ui(UiAction.PsbtLoaded(text.trim()))) },
                        enabled = entered,
                        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.PSBT_LOADED),
                    ) { Text("Check the signed copy") }
                    if (!entered) {
                        Text("Paste the signed copy or open its file to continue.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    TextButton(onClick = onBack, modifier = Modifier.heightIn(min = 48.dp)) { Text("Back to the unsigned copy") }
                }
            }
        },
    ) { pad ->
        ScreenColumn(pad, ime = false) {
            Text(
                "After your other device has signed the transaction, bring the signed copy back here. You will review it before anything is sent.",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            androidx.compose.material3.OutlinedTextField(
                value = text, onValueChange = { text = it },
                modifier = Modifier.fillMaxWidth().testTag(Ids.PSBT_IMPORT_FIELD),
                label = { Text("Signed transaction (PSBT)") }, minLines = 4,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Ascii, autoCorrectEnabled = false),
            )
            FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                FilledTonalButton(
                    onClick = {
                        val cm = context.getSystemService(android.content.Context.CLIPBOARD_SERVICE) as? android.content.ClipboardManager
                        val pasted = cm?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString().orEmpty()
                        if (pasted.isNotBlank()) text = pasted
                    },
                    modifier = Modifier.heightIn(min = 48.dp),
                ) { Text("Paste") }
                OutlinedButton(
                    onClick = { dispatch(Action.ImportSignedPsbt(ImportSignedPsbtAction.PSBT_IMPORT_SCAN)) },
                    modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.PSBT_IMPORT_SCAN),
                ) {
                    androidx.compose.material3.Icon(com.byteapps.graffito.ui.QrScannerIcon, contentDescription = null)
                    Text("Scan QR code", Modifier.padding(start = 8.dp))
                }
                OutlinedButton(
                    onClick = { dispatch(Action.ImportSignedPsbt(ImportSignedPsbtAction.PSBT_IMPORT_FILE)) },
                    modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.PSBT_IMPORT_FILE),
                ) { Text("Open file…") }
            }
        }
    }
}
