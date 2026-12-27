package com.byteapps.graffito.ui.screens

import com.byteapps.graffito.ui.MainButton
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.clickable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.runtime.remember
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.ui.QrCode
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.ShellTextField
import com.byteapps.graffito.ui.rememberShellField
import com.byteapps.graffito.ui.secretKeyboard
import com.byteapps.graffito.ui.secureDialogProperties
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.QuantumKeyState
import uniffi.graffito_shell.QuantumMessageKind
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ModalsAction
import uniffi.graffito_shell.PrivateKeysAction
import uniffi.graffito_shell.ModalsView
import uniffi.graffito_shell.PrivateKeysView
import uniffi.graffito_shell.QuantumKeysAction
import uniffi.graffito_shell.QuantumKeysView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.UiView
import uniffi.graffito_shell.ViewInput

// ----------------------------------------------------------------- private keys

/** The formats the shell can show, in its `PrivateSelect` vocabulary, with their labels. */
private val PRIVATE_FORMATS = listOf(
    "recovery" to "Recovery phrase",
    "xprv" to "Account key (xprv)",
    "hex" to "Notebook key (hex)",
    "wif" to "Notebook key (WIF)",
)

/** Whether the shell marked [format] available after its auth step (`reveal_has_*`). */
private fun available(view: PrivateKeysView, format: String): Boolean = when (format) {
    "recovery" -> view.revealHasRecovery
    "xprv" -> view.revealHasXprv
    "hex" -> view.revealHasHex
    "wif" -> view.revealHasWif
    else -> false
}

/**
 * The format whose value may be drawn: the shell's picked format, and only when the shell also marked it
 * available. The shell routes here only after its own auth step (`apply_reveal_private`) and fills a value only
 * when a format is picked, so before a pick nothing secret is on screen; checking both is the screen's own guard.
 */
fun shownPrivateFormat(ui: UiView, view: PrivateKeysView): String? =
    ui.revealPrivateFormat.takeIf { it.isNotEmpty() && available(view, it) }

/**
 * Settings, "Private keys": the full key export after the shell's authentication. One format on screen at a
 * time, as the Slint screen: chips pick it (`PrivateSelect`), hex and WIF add the notebook picker
 * (`PrivatePickNotebook`), the recovery phrase toggles between words and SeedQR (`reveal_show_seedqr`, a
 * UI-written field) and has no Copy: it is for paper, and the shell refuses to copy it. For the others the pinned Copy hands the shell's own [Secret] back (`CopySecret`): the shell writes the
 * clipboard through the host's sensitive path. Secret values are read with `reveal()` only where they are
 * drawn and are not remembered here; the route is capture-proof ([com.byteapps.graffito.ui.SECURE_ROUTES]).
 * There is no QR zoom and no text selection on a secret.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PrivateKeysScreen(
    ui: UiView,
    view: PrivateKeysView,
    onSelect: (String) -> Unit,
    onPickNotebook: (Int) -> Unit,
    onShowSeedQr: (Boolean) -> Unit,
    onCopy: () -> Unit,
    onBack: () -> Unit,
) {
    val shown = shownPrivateFormat(ui, view)
    val canCopy = shown != null && !view.revealPrivateValue.isEmpty()
    ScreenScaffold(
        Route.PRIVATE_KEYS, "Private keys", onBack, compact = true,
        bottomBar = {
            if (shown != "recovery") PinnedBar {
                Column(Modifier.padding(horizontal = screenMargin(), vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (!canCopy) {
                        Text("Choose a format to show it first.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    MainButton(
                        onClick = onCopy, enabled = canCopy,
                        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.PRIVATE_KEY_COPY),
                    ) { Text("Copy") }
                }
            }
        },
    ) { pad ->
        ScreenColumn(pad, ime = false) {
            Surface(shape = RoundedCornerShape(12.dp), color = MaterialTheme.colorScheme.errorContainer, modifier = Modifier.fillMaxWidth()) {
                Text(
                    "Make sure no cameras or onlookers — anyone who captures a private key below controls the funds and can read every private note.",
                    Modifier.padding(horizontal = 16.dp, vertical = 12.dp), style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onErrorContainer,
                )
            }
            if (ui.revealFingerprint.isNotEmpty()) {
                Text(fingerprintLine(ui.revealFingerprint), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                for ((format, label) in PRIVATE_FORMATS) {
                    if (!available(view, format)) continue
                    FilterChip(
                        selected = shown == format, onClick = { onSelect(format) }, label = { Text(label) },
                        modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.privateKeyFormat(format)),
                    )
                }
            }
            if (shown == null) {
                Text("Tap a format to reveal it. Only one is ever shown at a time.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (shown == "hex" || shown == "wif") {
                Text("Notebook", style = MaterialTheme.typography.titleSmall)
                Column(Modifier.selectableGroup()) {
                    view.revealNbRows.forEachIndexed { i, nb ->
                        val selected = nb.index == view.revealNbIndex
                        Row(
                            Modifier.fillMaxWidth().heightIn(min = 56.dp)
                                .selectable(selected = selected, role = Role.RadioButton) { onPickNotebook(nb.index) }
                                .testTag(Ids.privateKeyNotebookRow(i)).padding(horizontal = 4.dp),
                            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            RadioButton(selected = selected, onClick = null)
                            Column(Modifier.weight(1f)) {
                                Text(nb.name, style = MaterialTheme.typography.bodyLarge)
                                MonoText(nb.addr, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    }
                }
            }
            when (shown) {
                "recovery" -> {
                    if (view.revealShowSeedqr) {
                        val qr = view.revealSeedqrImage
                        Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                            // Drawn from the shell's secret matrix at this point only; not remembered.
                            QrCode(qr, 264.dp, Modifier.testTag(Ids.PRIVATE_KEY_QR), description = "SeedQR of your recovery phrase")
                        }
                    } else {
                        WordGrid(view.revealWordList.reveal(), tag = Ids.PRIVATE_KEY_VALUE)
                    }
                    OutlinedButton(
                        onClick = { onShowSeedQr(!view.revealShowSeedqr) },
                        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag(Ids.PRIVATE_KEY_SEEDQR_TOGGLE),
                    ) { Text(if (view.revealShowSeedqr) "Show words" else "Show as SeedQR") }
                }
                "xprv", "hex", "wif" -> {
                    Surface(
                        shape = RoundedCornerShape(12.dp), color = MaterialTheme.colorScheme.surfaceContainerHigh,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        // No SelectionContainer: a selection would copy through the plain clipboard.
                        Text(
                            view.revealPrivateValue.reveal(),
                            Modifier.padding(12.dp).testTag(Ids.PRIVATE_KEY_VALUE),
                            style = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
                        )
                    }
                    val qr = view.revealPrivateQr
                    if (!qr.isEmpty()) {
                        Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                            QrCode(qr, 248.dp, Modifier.testTag(Ids.PRIVATE_KEY_QR), description = "QR code of the private key")
                        }
                    }
                }
                else -> {}
            }
            StatusLine(ui.status)
        }
    }
}

// ----------------------------------------------------------------- quantum keys

/** The intro for a key that has no quantum key of its own to share. */
internal const val OWN_QUANTUM_KEY_INTRO = "A separate quantum key, under Advanced, can protect your notes to yourself against future quantum computers."

private val PQ_LEVELS = listOf("512", "768", "1024")

/** On the closed Advanced row, when the card inside that says it (`copy::QUANTUM_KEY_LOST_CARD`) is hidden. */
internal const val QUANTUM_KEY_LOST_SIGN = "Your saved quantum key can't be opened"

/**
 * Whether the shell's line is pinned: always, except that a key that can't be opened has a card that says so and has
 * Remove. A line that is not pinned does not hold Advanced open either. A key that could not be read has no such card.
 */
private fun quantumLinePinned(ui: UiView, view: QuantumKeysView): Boolean = !(
    view.pqImportErrorKind == QuantumMessageKind.KEY_STATE && view.pqKeyState == QuantumKeyState.LOST && ui.pqImportFp.isNotEmpty()
)

private fun levelDescription(view: QuantumKeysView, level: String): String = when (level) {
    "512" -> view.pqDesc512
    "768" -> view.pqDesc768
    else -> view.pqDesc1024
}

/**
 * Settings, "Quantum keys": the seed-derived ML-KEM receive key at the top with "Copy notebook's public key" pinned
 * (`PqCopyPublic`, the shell copies the public armor through the plain clipboard, as the Slint app does). An
 * Advanced disclosure holds the level picker (`PqSetLevel`) and the separate, non-seed "my quantum key": its
 * public half (`PqImportedCopyPublic` and its public QR), Generate with optional extra entropy (`PqGenerate`, the
 * shell asks to replace an existing key first) and Import (`PqImport*`). The extra-entropy and import fields are
 * secret fields of the shell (`pq_gen_extra`, `pq_import_text`), written as [ViewInput]s like the import screen's.
 *
 * Backups, as the Slint screen: the seed-derived key's optional "Backup private key…" (`OpenPqBackupConfirm`, then
 * the shell's Copy through the sensitive clipboard; no Save on a phone, as the Slint mobile build), and for "my
 * quantum key" — which is NOT seed-derived, so this is its only backup — "Export private key…"
 * (`OpenPqExportPrivateConfirm`: a warning, then the shell's reveal of the armor as a QR with Copy) and "Remove my
 * quantum key" (`PqImportRemove`, behind a confirm dialog this screen adds).
 *
 * To replace or remove a saved key that still opens, the shell shows the system prompt after the question, where the
 * phone has a screen lock. While a check is up ([lockCheckUp]) the controls that lead there are off. The shell's line
 * about it (`pqImportError`) is pinned, since the tap that led to it can be anywhere in the list ([quantumLinePinned]). The dialogs are drawn at the root
 * ([PqBackupConfirmDialog], [PqExportPrivateDialog]); the remove confirm is local to this screen.
 */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
fun QuantumKeysScreen(
    ui: UiView,
    view: QuantumKeysView,
    /** A screen lock check is up (`AndroidPlatformHost.checking`): a replace or a remove is waiting for its answer. */
    lockCheckUp: Boolean,
    dispatch: (Action) -> Unit,
    input: (ViewInput) -> Long,
    onBack: () -> Unit,
) {
    val hasDerived = view.pqKeyFingerprint.isNotEmpty()
    val lost = view.pqKeyState == QuantumKeyState.LOST
    // A lost key opens Advanced, where Remove is, once: on arrival, or when the key turns out to be lost. It can be closed.
    var advanced by rememberSaveable { mutableStateOf(lost) }
    var wasLost by rememberSaveable { mutableStateOf(lost) }
    LaunchedEffect(lost) {
        if (lost && !wasLost) advanced = true
        wasLost = lost
    }
    // The remove confirm (local: `PqImportRemove` asks no question of its own; the shell goes on to the prompt, or removes). Not secret.
    var confirmRemove by rememberSaveable { mutableStateOf(false) }
    // A message in the bar is about something inside Advanced: keep it open while there is one. The hidden line of a
    // lost key does not count, or the row could not close it.
    val open = advanced || (view.pqImportError.isNotEmpty() && quantumLinePinned(ui, view))
    val extra = rememberShellField(view.pqGenExtra.reveal(), ViewSection.QUANTUM_KEYS) { input(ViewInput.PqGenExtra(RedactedSecret(it))) }
    val importField = rememberShellField(view.pqImportText.reveal(), ViewSection.QUANTUM_KEYS) { input(ViewInput.PqImportText(RedactedSecret(it))) }
    // Generate and Import write the keychain: a second tap before the shell answers must not run it again.
    val guard = rememberActionGuard(ViewSection.QUANTUM_KEYS, ViewSection.UI)
    val levelName = "ML-KEM-" + view.pqKeyLevel.ifEmpty { "768" }
    ScreenScaffold(
        Route.QUANTUM_KEYS, "Quantum keys", onBack,
        bottomBar = {
            PinnedBar {
                if (quantumLinePinned(ui, view)) {
                    PinnedStatus(view.pqImportError, Ids.PQ_ERROR, error = view.pqImportErrorKind != QuantumMessageKind.NOTICE)
                }
                Column(Modifier.padding(horizontal = screenMargin(), vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (!hasDerived) {
                        Text("This key has no quantum key to share.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    MainButton(
                        onClick = { dispatch(Action.QuantumKeys(QuantumKeysAction.PqCopyPublic)) }, enabled = hasDerived,
                        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.PQ_COPY_PUBLIC),
                    ) { Text("Copy notebook's public key") }
                }
            }
        },
    ) { pad ->
        ScreenColumn(pad, ime = false) {
            // A key without a recovery phrase or extended key (WIF, hex) has no such key, only one made or imported under Advanced.
            if (hasDerived) Text(
                "A quantum receive key for this notebook, layered on top of your normal note encryption. Share the public half so others can seal directed notes to you with quantum protection — it comes back whenever you restore your key.",
                style = MaterialTheme.typography.bodyMedium,
            )
            else if (!ui.watchOnly) Text(OWN_QUANTUM_KEY_INTRO, style = MaterialTheme.typography.bodyMedium)
            if (hasDerived) {
                Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainer), modifier = Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text("Your notebook's quantum key", style = MaterialTheme.typography.titleMedium)
                        Text(levelName, style = MaterialTheme.typography.bodyMedium)
                        MonoText(view.pqKeyFingerprint, Modifier.testTag(Ids.PQ_FINGERPRINT), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text(
                            "Derived from your key — it comes back whenever you restore that key; backup is optional.",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Text("Backup", style = MaterialTheme.typography.titleSmall)
                Text(
                    "Optional — this key comes back whenever you restore your key. Only do this if you want a separate copy outside the app.",
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                OutlinedButton(
                    onClick = { dispatch(Action.Ui(UiAction.OpenPqBackupConfirm)) },
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag(Ids.PQ_OPEN_BACKUP),
                ) { Text("Backup private key…") }
            }
            ListItem(
                headlineContent = { Text("Advanced", style = MaterialTheme.typography.titleMedium) },
                supportingContent = {
                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text("Parameter level, a separate key, import", style = MaterialTheme.typography.bodyMedium)
                        if (lost && !open) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            // The words beside the icon say it, so no description.
                            Icon(com.byteapps.graffito.ui.ErrorIcon, contentDescription = null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.error)
                            Text(QUANTUM_KEY_LOST_SIGN, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurface)
                        }
                    }
                },
                trailingContent = {
                    Icon(if (open) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown, contentDescription = if (open) "Collapse" else "Expand")
                },
                modifier = Modifier.heightIn(min = 56.dp).clickable(role = Role.Button) { advanced = !open }.testTag(Ids.PQ_ADVANCED_TOGGLE),
            )
            if (open) {
                Text("Parameter level", style = MaterialTheme.typography.titleSmall)
                for (level in PQ_LEVELS) {
                    ChoiceCard(
                        "ML-KEM-$level", levelDescription(view, level),
                        onClick = { dispatch(Action.QuantumKeys(QuantumKeysAction.PqSetLevel(level))) },
                        tag = Ids.pqLevel(level), highlight = view.pqKeyLevel == level,
                    )
                }
                HorizontalDivider()
                Text("My quantum key", style = MaterialTheme.typography.titleMedium)
                Text(
                    "A personal ML-KEM key that does NOT come from your recovery phrase — generate one here, or import one (a Graffito private-key export, or an OpenPGP key with an RFC 9980 ML-KEM-768+X25519 component). Self-notes sealed with quantum protection use THIS key, never your notebook's quantum key.",
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (ui.pqImportFp.isNotEmpty()) {
                    OutlinedCard(Modifier.fillMaxWidth()) {
                        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(ui.pqImportFp, Modifier.testTag(Ids.PQ_MY_KEY), style = MaterialTheme.typography.bodyMedium)
                            if (ui.pqImportSource.isNotEmpty()) {
                                Text(ui.pqImportSource, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            // A key that can't be opened has nothing to copy or export, and keeps only Remove. Every
                            // other one keeps Export, its only backup.
                            if (!lost) {
                                Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                                    QrCode(view.pqImportedPublicQr, 200.dp, description = "QR code of your quantum public key")
                                }
                                FilledTonalButton(
                                    onClick = { dispatch(Action.QuantumKeys(QuantumKeysAction.PqImportedCopyPublic)) },
                                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag(Ids.PQ_IMPORTED_COPY_PUBLIC),
                                ) { Text("Copy this public key") }
                                OutlinedButton(
                                    onClick = { dispatch(Action.Ui(UiAction.OpenPqExportPrivateConfirm)) },
                                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag(Ids.PQ_OPEN_EXPORT),
                                ) { Text("Export private key…") }
                            }
                            HorizontalDivider()
                            Text(
                                if (lost) "Notes sealed to this key can't be read on this phone. Removing it lets you add a key again."
                                else "If you remove this key, notes sealed to it can't be read unless you have a backup of it.",
                                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error,
                            )
                            val removeInView = remember { BringIntoViewRequester() }
                            if (lost) LaunchedEffect(Unit) {
                                withFrameNanos { } // the button has its place only after the first layout
                                removeInView.bringIntoView()
                            }
                            TextButton(
                                onClick = { confirmRemove = true }, enabled = !lockCheckUp,
                                modifier = Modifier.bringIntoViewRequester(removeInView).fillMaxWidth().heightIn(min = 48.dp).testTag(Ids.PQ_REMOVE_KEY),
                            ) { Text("Remove my quantum key", color = if (lockCheckUp) Color.Unspecified else MaterialTheme.colorScheme.error) }
                        }
                    }
                }
                Text("Generate a new key", style = MaterialTheme.typography.titleSmall)
                Text("Generated at the parameter level chosen above ($levelName).", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                ShellTextField(
                    state = extra, modifier = Modifier.testTag(Ids.PQ_EXTRA_FIELD),
                    label = "Extra randomness (optional)", placeholder = "e.g. a passphrase or dice rolls",
                    singleLine = true, sensitiveClipboard = true, keyboardOptions = secretKeyboard(ImeAction.Done),
                    supportingText = {
                        Text("Type anything — a passphrase, dice rolls. Mixed WITH the system's randomness, it can only add strength, never replace it.")
                    },
                )
                FilledTonalButton(
                    onClick = { guard.run { dispatch(Action.QuantumKeys(QuantumKeysAction.PqGenerate)) } }, enabled = !guard.busy && !lockCheckUp,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag(Ids.PQ_GENERATE),
                ) { Text("Generate") }
                HorizontalDivider()
                Text("Import a key", style = MaterialTheme.typography.titleSmall)
                Text(
                    "Import someone else's — or your own already-exported — ML-KEM SECRET key so this device can use it: a Graffito private-key export, or an OpenPGP key with an RFC 9980 ML-KEM-768+X25519 component.",
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                ShellTextField(
                    state = importField, modifier = Modifier.testTag(Ids.PQ_IMPORT_FIELD),
                    label = "Quantum key to import", minLines = 3, sensitiveClipboard = true, keyboardOptions = secretKeyboard(),
                )
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    TextButton(
                        onClick = { dispatch(Action.QuantumKeys(QuantumKeysAction.PqImportPaste)) },
                        modifier = Modifier.weight(1f).heightIn(min = 48.dp).testTag(Ids.PQ_IMPORT_PASTE),
                    ) { Text("Paste") }
                    TextButton(
                        onClick = { dispatch(Action.QuantumKeys(QuantumKeysAction.PqImportFile)) },
                        modifier = Modifier.weight(1f).heightIn(min = 48.dp).testTag(Ids.PQ_IMPORT_FILE),
                    ) { Text("From file…") }
                }
                FilledTonalButton(
                    onClick = { guard.run { dispatch(Action.QuantumKeys(QuantumKeysAction.PqImportSubmit)) } },
                    enabled = importField.text.isNotBlank() && !guard.busy && !lockCheckUp,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag(Ids.PQ_IMPORT_SUBMIT),
                ) { Text("Import") }
            }
            StatusLine(ui.status)
        }
    }
    if (confirmRemove && ui.pqImportFp.isNotEmpty()) {
        PqRemoveConfirmDialog(
            lost = lost,
            lockCheckUp = lockCheckUp,
            onRemove = { confirmRemove = false; dispatch(Action.QuantumKeys(QuantumKeysAction.PqImportRemove)) },
            onCancel = { confirmRemove = false },
        )
    }
}

/** Confirms "Remove my quantum key" (`PqImportRemove`): the shell then deletes the key for good, after its prompt where one is due. */
@Composable
fun PqRemoveConfirmDialog(lost: Boolean, lockCheckUp: Boolean, onRemove: () -> Unit, onCancel: () -> Unit) {
    AlertDialog(
        onDismissRequest = onCancel,
        properties = secureDialogProperties(),
        modifier = Modifier.testTag(Ids.PQ_REMOVE_DIALOG),
        title = { Text("Remove your quantum key?") },
        text = {
            Text(
                (if (lost) "Notes sealed to this key can't be read unless you have a backup of it."
                else "Notes sealed to this key can't be read again unless you have a backup of it.") + " This cannot be undone.",
                style = MaterialTheme.typography.bodyMedium,
            )
        },
        confirmButton = {
            TextButton(onClick = onRemove, enabled = !lockCheckUp, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.PQ_REMOVE_CONFIRM)) {
                Text("Remove key", color = if (lockCheckUp) Color.Unspecified else MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = {
            TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.PQ_REMOVE_CANCEL)) { Text("Cancel") }
        },
    )
}

/**
 * The seed-derived key's backup confirmation (`Modal::PqBackupConfirm`), the Slint dialog's copy. Copy is the shell's
 * `PqCopyPrivate`: it derives the armor and writes it through the host's sensitive clipboard; nothing secret is drawn
 * here. Cancel is the shell's back (which closes the dialog).
 */
@Composable
fun PqBackupConfirmDialog(onCopy: () -> Unit, onCancel: () -> Unit) {
    AlertDialog(
        onDismissRequest = onCancel,
        properties = secureDialogProperties(),
        modifier = Modifier.testTag(Ids.MODAL_PQ_BACKUP),
        title = { Text("Back up your quantum private key?") },
        text = {
            Text(
                "Anyone who gets this key can read notes sealed to it. It comes back whenever you restore your key — only do this if you want a separate copy.",
                style = MaterialTheme.typography.bodyMedium,
            )
        },
        confirmButton = {
            TextButton(onClick = onCopy, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.PQ_BACKUP_COPY)) { Text("Copy") }
        },
        dismissButton = {
            TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NAV_BACK)) { Text("Cancel") }
        },
    )
}

/**
 * Export of "my quantum key" (`Modal::PqExportPrivateConfirm`, then `Modal::PqImportedPrivate`), the Slint dialog's
 * two steps and copy: a warning with Reveal (`PqImportedRevealPrivate`), and only after it the armor as a QR with Copy
 * (`PqImportedCopyPrivate`, the shell's sensitive clipboard) and Done. Cancel and Done are the shell's back, which
 * hides the revealed armor (`PqImportedHidePrivate`) and closes the dialog. The armor text itself is never drawn (as
 * Slint: QR and Copy only); the QR is read from the shell's secret matrix only here. The revealed step's window is
 * always capture-proof.
 */
@Composable
fun PqExportPrivateDialog(view: ModalsView, onReveal: () -> Unit, onCopy: () -> Unit, onClose: () -> Unit) {
    val revealed = !view.pqImportedPrivateValue.isEmpty()
    AlertDialog(
        onDismissRequest = onClose,
        properties = secureDialogProperties(always = revealed),
        modifier = Modifier.testTag(if (revealed) Ids.MODAL_PQ_EXPORTED else Ids.MODAL_PQ_EXPORT),
        title = { Text(if (revealed) "Your quantum private key" else "Export your quantum private key?") },
        text = {
            if (revealed) {
                val qr = view.pqImportedPrivateQr
                Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                    if (!qr.isEmpty()) {
                        QrCode(qr, 232.dp, Modifier.testTag(Ids.PQ_EXPORTED_QR), description = "QR code of your quantum private key")
                    }
                }
            } else {
                Text(
                    "Anyone who gets this can read every quantum-sealed note you have. Use this to back it up, or to mirror the key onto another device — the Prime app imports this same armor.",
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
        },
        confirmButton = {
            if (revealed) {
                TextButton(onClick = onCopy, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.PQ_EXPORTED_COPY)) { Text("Copy") }
            } else {
                TextButton(onClick = onReveal, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.PQ_EXPORT_REVEAL)) { Text("Reveal") }
            }
        },
        dismissButton = {
            TextButton(
                onClick = onClose,
                modifier = Modifier.heightIn(min = 48.dp).testTag(if (revealed) Ids.PQ_EXPORTED_DONE else Ids.NAV_BACK),
            ) { Text(if (revealed) "Done" else "Cancel") }
        },
    )
}

/**
 * The shell's guard before Generate or Import replaces "my quantum key" (`Modal::PqReplaceConfirm`). Its copy is
 * the Slint dialog's; for a lost key it says what is so already. A secure window over the secure quantum-keys screen.
 */
@Composable
fun PqReplaceConfirmDialog(lost: Boolean, lockCheckUp: Boolean, onReplace: () -> Unit, onCancel: () -> Unit) {
    AlertDialog(
        onDismissRequest = onCancel,
        properties = secureDialogProperties(),
        modifier = Modifier.testTag(Ids.MODAL_PQ_REPLACE),
        title = { Text("Replace your quantum key?") },
        text = {
            Text(
                (if (lost) "Notes sealed to your current key can't be read unless you have a backup of it."
                else "Notes sealed to your current key can't be read again unless you have a backup of it.") + " This cannot be undone.",
                style = MaterialTheme.typography.bodyMedium,
            )
        },
        confirmButton = {
            TextButton(onClick = onReplace, enabled = !lockCheckUp, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.PQ_REPLACE_CONFIRM)) {
                Text("Replace key", color = if (lockCheckUp) Color.Unspecified else MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = {
            TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.PQ_REPLACE_CANCEL)) { Text("Cancel") }
        },
    )
}

/** The actions of [PqReplaceConfirmDialog]: Replace runs the shell's pending generate or import, Cancel drops it. */
val PQ_REPLACE_CONFIRM_ACTION: Action = Action.Ui(UiAction.PqReplaceConfirm)
val PQ_REPLACE_CANCEL_ACTION: Action = Action.Modals(ModalsAction.PqReplaceCancel)

/** Copy of the shown private key: the shell's own secret value goes back to the shell, never revealed here. */
fun privateKeyCopyAction(view: PrivateKeysView): Action = Action.PrivateKeys(PrivateKeysAction.CopySecret(view.revealPrivateValue))

/** The actions of [PqBackupConfirmDialog] and [PqExportPrivateDialog]. Cancel and Done are `NavBack`. */
val PQ_BACKUP_COPY_ACTION: Action = Action.Modals(ModalsAction.PqCopyPrivate)
val PQ_EXPORT_REVEAL_ACTION: Action = Action.Modals(ModalsAction.PqImportedRevealPrivate)
val PQ_EXPORTED_COPY_ACTION: Action = Action.Modals(ModalsAction.PqImportedCopyPrivate)
