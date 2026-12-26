package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ChangeAction
import uniffi.graffito_shell.ChangeView
import uniffi.graffito_shell.UiView
import uniffi.graffito_shell.ViewInput

/** The pick in force: an explicit one, else the shell's own default, else the notebook (the shell never leaves it empty once Change is built). */
fun effectiveChangeChoice(ui: UiView, view: ChangeView): String = ui.changeChoice.ifEmpty { view.changeDefaultChoice.ifEmpty { "notebook" } }

/**
 * Where the leftover coins of this note go: the last section of Pay from. One choice, a row per place, each saying what
 * that means; the default is marked. A custom address is checked by the shell and the reason is shown under the field.
 * [customField] is around that field, for whoever scrolls to it.
 */
@Composable
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
internal fun ChangeSection(ui: UiView, view: ChangeView, customField: BringIntoViewRequester, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, modifier: Modifier = Modifier) {
    val custom = effectiveChangeChoice(ui, view) == "custom"
    // The field opens below the list, and its error below the field: both are brought into view when they appear. Not for
    // what was there when the screen opened, or everyone with a custom address would land here instead of at the sources.
    val opened = remember { booleanArrayOf(true) }
    LaunchedEffect(custom, view.changeError) {
        if (custom && !opened[0]) customField.bringIntoView()
        opened[0] = false
    }
    Column(modifier.fillMaxWidth()) {
        Text("Change", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
        Text(
            "What is left over after the note and its fee. Choose where it goes.",
            Modifier.padding(top = 4.dp, bottom = 8.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        OutlinedCard(Modifier.fillMaxWidth()) {
            Column(Modifier.selectableGroup()) {
                if (ui.spendingCapable && ui.spendingEnabled) {
                    Choice(
                        "Spending wallet (a new address)", view.changeSpendingLine, "A new address, never used before: keeps your funds unlinked.",
                        "spending", ui, view, dispatch,
                    )
                }
                Choice("Back to your notebook", view.changeNotebookLine, "Leftover funds return to this notebook.", "notebook", ui, view, dispatch)
                for (fw in ui.fundingWallets) {
                    Choice("Back to ${fw.label}", fw.changeAddr, "Leftover goes to a new address in ${fw.label}.", "wallet:${fw.id}", ui, view, dispatch)
                }
                Choice("Custom address…", "", "Send it to an address you type.", "custom", ui, view, dispatch)
            }
            if (custom) {
                Column(
                    Modifier.bringIntoViewRequester(customField).padding(horizontal = 16.dp, vertical = 8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    ChangeAddressField(ui, view, dispatch, input)
                }
            } else if (view.changeError.isNotEmpty()) {
                Text(changeErrorWithHint(view.changeError), Modifier.padding(horizontal = 16.dp, vertical = 8.dp), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}

@Composable
private fun Choice(title: String, line: String, meaning: String, key: String, ui: UiView, view: ChangeView, dispatch: (Action) -> Unit) {
    val selected = effectiveChangeChoice(ui, view) == key
    ListItem(
        headlineContent = { Text(title + if (view.changeDefaultChoice == key) " (default)" else "") },
        supportingContent = {
            Column {
                if (line.isNotEmpty()) Text(line)
                Text(meaning)
            }
        },
        leadingContent = { RadioButton(selected = selected, onClick = null) },
        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .selectable(selected = selected, role = Role.RadioButton, onClick = { dispatch(Action.Change(ChangeAction.ChangePick(key))) })
            .testTag(Ids.CHANGE_PICK),
    )
}
