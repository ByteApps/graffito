package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.runtime.remember
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ChangeAction
import uniffi.graffito_shell.ChangeView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiView
import uniffi.graffito_shell.ViewInput
import com.byteapps.graffito.ui.ScreenScaffold

/**
 * Where the leftover coins of this note go. One choice, a row per place, each saying what that means; the
 * default is marked with the shell's own reason. A custom address is checked by the shell and the reason is
 * shown under the field. (The Slint screen's scan button is not here: there is no camera scanner on Android yet.)
 */
@Composable
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
fun ChangeScreen(ui: UiView, view: ChangeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, onBack: () -> Unit) {
    // Picking "Custom address…" opens its field below the list; at large font sizes that is below the fold, so the
    // field (and the error under it) is brought into view when it opens and whenever the error changes.
    val customField = remember { androidx.compose.foundation.relocation.BringIntoViewRequester() }
    androidx.compose.runtime.LaunchedEffect(ui.changeChoice == "custom", view.changeError) {
        if (ui.changeChoice == "custom") customField.bringIntoView()
    }
    ScreenScaffold(Route.CHANGE, "Change", onBack, compact = true) { pad ->
        Column(Modifier.fillMaxSize().padding(pad).imePadding().verticalScroll(rememberScrollState()).padding(vertical = 8.dp)) {
            Text(
                "What is left over after the note and its fee goes back to you. Choose where it lands.",
                Modifier.padding(horizontal = 16.dp, vertical = 8.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Column(Modifier.selectableGroup()) {
                if (ui.spendingCapable && ui.spendingEnabled) {
                    Choice(
                        "Spending wallet · fresh change", view.changeSpendingLine, "A new address, never used before: keeps your funds unlinked.",
                        "spending", ui, view, dispatch,
                    )
                }
                Choice("Notebook", view.changeNotebookLine, "Reuses your public notebook address.", "notebook", ui, view, dispatch)
                for (fw in ui.fundingWallets) {
                    Choice("${fw.label} change", fw.changeAddr, "${fw.label}'s change chain.", "wallet:${fw.id}", ui, view, dispatch)
                }
                Choice("Custom address…", "", "Send it to an address you type.", "custom", ui, view, dispatch)
            }
            if (ui.changeChoice == "custom") {
                Column(
                    Modifier.bringIntoViewRequester(customField).padding(horizontal = 16.dp, vertical = 8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    ChangeAddressField(ui, view, dispatch, input)
                }
            } else if (view.changeError.isNotEmpty()) {
                Text(view.changeError, Modifier.padding(horizontal = 16.dp), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
            }
            Text("Now: ${ui.changeDestLabel}", Modifier.padding(horizontal = 16.dp, vertical = 8.dp), style = MaterialTheme.typography.bodyMedium)
            StatusLine(ui.status, Modifier.padding(horizontal = 16.dp))
        }
    }
}

@Composable
private fun Choice(title: String, line: String, meaning: String, key: String, ui: UiView, view: ChangeView, dispatch: (Action) -> Unit) {
    val selected = ui.changeChoice == key
    ListItem(
        headlineContent = { Text(title + if (view.changeDefaultChoice == key) " (default)" else "") },
        supportingContent = {
            Column {
                if (line.isNotEmpty()) Text(line)
                if (view.changeDefaultChoice == key && view.changeDefaultReason.isNotEmpty()) Text(view.changeDefaultReason)
                Text(meaning)
            }
        },
        leadingContent = { RadioButton(selected = selected, onClick = null) },
        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .selectable(selected = selected, role = Role.RadioButton, onClick = { dispatch(Action.Change(ChangeAction.ChangePick(key))) })
            .testTag(Ids.CHANGE_PICK),
    )
}
