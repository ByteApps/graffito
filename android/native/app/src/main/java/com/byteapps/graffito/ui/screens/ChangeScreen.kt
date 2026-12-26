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
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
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
 * [customField] is around that field, for whoever scrolls to it. [inUse]: the last thing the user did was in this section;
 * the screen around it clears that when anything else on it is used.
 */
@Composable
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
internal fun ChangeSection(ui: UiView, view: ChangeView, customField: BringIntoViewRequester, inUse: MutableState<Boolean>, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, modifier: Modifier = Modifier) {
    val custom = effectiveChangeChoice(ui, view) == "custom"
    val act = { a: Action -> inUse.value = true; dispatch(a) }
    // The field opens below the list, and its error below the field: both are brought into view when they appear, but
    // only while the user is here. A coin tapped above can change the error too, and must not move the page.
    val wasCustom = remember { booleanArrayOf(custom) }
    LaunchedEffect(custom, view.changeError) {
        val opened = custom && !wasCustom[0]
        wasCustom[0] = custom
        if (inUse.value && (opened || (custom && view.changeError.isNotEmpty()))) customField.bringIntoView()
    }
    Column(modifier.fillMaxWidth()) {
        Text("Change", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
        Text(
            "The leftover after the note and its fee. Choose where it goes.",
            Modifier.padding(top = 4.dp, bottom = 8.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        OutlinedCard(Modifier.fillMaxWidth()) {
            Column(Modifier.selectableGroup()) {
                if (ui.spendingCapable && ui.spendingEnabled) {
                    Choice(
                        // The shell's line is "<address> · change #<n>".
                        "Spending wallet", view.changeSpendingLine.substringBefore(" · ").let { if (it.isEmpty()) "A new address keeps your funds unlinked." else "New address $it, keeps your funds unlinked." },
                        "spending", ui, view, act,
                    )
                }
                Choice("Back to your notebook", "The leftover returns to this notebook.", "notebook", ui, view, act)
                for (fw in ui.fundingWallets) {
                    Choice("Back to ${fw.label}", if (fw.changeAddr.isEmpty()) "The leftover returns to this wallet." else "New address ${fw.changeAddr}", "wallet:${fw.id}", ui, view, act)
                }
                Choice("Custom address…", "Send it to an address you type.", "custom", ui, view, act)
            }
            if (custom) {
                Column(
                    Modifier.bringIntoViewRequester(customField).onFocusChanged { if (it.hasFocus) inUse.value = true }.padding(horizontal = 16.dp, vertical = 8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    ChangeAddressField(ui, view, act, input)
                }
            } else if (view.changeError.isNotEmpty()) {
                Text(changeErrorWithHint(view.changeError), Modifier.padding(horizontal = 16.dp, vertical = 8.dp), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}

@Composable
private fun Choice(title: String, meaning: String, key: String, ui: UiView, view: ChangeView, dispatch: (Action) -> Unit) {
    val selected = effectiveChangeChoice(ui, view) == key
    ListItem(
        headlineContent = { Text(title + if (view.changeDefaultChoice == key) " (default)" else "") },
        supportingContent = { Text(meaning) },
        leadingContent = { RadioButton(selected = selected, onClick = null) },
        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .selectable(selected = selected, role = Role.RadioButton, onClick = { dispatch(Action.Change(ChangeAction.ChangePick(key))) })
            .testTag(Ids.CHANGE_PICK),
    )
}
