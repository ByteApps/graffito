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
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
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
 * that means; the default is marked. A place that cannot be used has the reason under the list or the field.
 * [detail] is around that part ([ChangeCard]), for whoever scrolls to it. [inUse]: the last thing the user did was in this section;
 * the screen around it clears that when anything else on it is used.
 */
@Composable
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
internal fun ChangeSection(ui: UiView, view: ChangeView, detail: BringIntoViewRequester, inUse: MutableState<Boolean>, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, modifier: Modifier = Modifier) {
    val picked = effectiveChangeChoice(ui, view)
    val custom = picked == "custom"
    val act = { a: Action -> inUse.value = true; dispatch(a) }
    // The field and a refusal open below the list: they are brought into view when they appear or the pick changes, but
    // only while the user is here. A coin tapped above can change the error too, and must not move the page.
    val wasCustom = remember { booleanArrayOf(custom) }
    LaunchedEffect(picked, view.changeError) {
        val opened = custom && !wasCustom[0]
        wasCustom[0] = custom
        if (inUse.value && (opened || view.changeError.isNotEmpty())) detail.bringIntoView()
    }
    Column(modifier.fillMaxWidth()) {
        Text("Change", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
        Text(
            "The leftover after the note and its fee. Choose where it goes.",
            Modifier.padding(top = 4.dp, bottom = 8.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        ChangeCard(ui, view, detail, act, input, Modifier.onFocusChanged { if (it.hasFocus) inUse.value = true })
    }
}

/** A place for the leftover: the shell's [key] for it, its name and one line on what it means. */
internal data class ChangePlace(val key: String, val title: String, val line: String)

/**
 * Who pays, as the shell names it ("notebook", "spending" or "wallet:<id>"), when that is one payer for certain; else null.
 * [activeWallets] are the external wallets in use by the shell: only such a one is asked where the change goes.
 */
internal fun certainPayer(payFrom: String, external: Boolean, mixed: Boolean, spending: Boolean, activeWallets: List<String>): String? = when {
    mixed -> null
    external -> payFrom.takeIf { it.startsWith("wallet:") && it.removePrefix("wallet:") in activeWallets }
    payFrom == "notebook" || (payFrom == "spending" && spending) -> payFrom
    else -> null
}

/**
 * Whether [payer] always refuses [place], as `State::change_paid_by` in the shell: one payer sends the leftover back to
 * itself or to a typed address, and a watch-only notebook to itself only. Of a payer that is not certain (null) nothing is said.
 */
internal fun payerRefusesPlace(payer: String?, place: String, watchOnly: Boolean): Boolean = when {
    payer == null || place == payer -> false
    place == "custom" -> watchOnly && payer == "notebook"
    else -> true
}

/**
 * The places Change offers, in order: not one that the payer always refuses, unless it is picked now (its reason is
 * under the list). The one list: Pay from and the short Change sheet both draw it.
 */
internal fun changePlaces(ui: UiView, view: ChangeView): List<ChangePlace> {
    val payer = certainPayer(ui.payFrom, ui.fundExternal, ui.mixedLinkageHint, ui.spendingCapable && ui.spendingEnabled, ui.fundingWallets.filter { it.active }.map { it.id })
    val picked = effectiveChangeChoice(ui, view)
    return allChangePlaces(ui, view).filter { it.key == picked || !payerRefusesPlace(payer, it.key, ui.watchOnly) }
}

private fun allChangePlaces(ui: UiView, view: ChangeView): List<ChangePlace> = buildList {
    if (ui.spendingCapable && ui.spendingEnabled) {
        // The shell's line is "<address> · change #<n>".
        val address = view.changeSpendingLine.substringBefore(" · ")
        add(ChangePlace("spending", "Spending wallet", if (address.isEmpty()) "A new address keeps your funds unlinked." else "New address $address, keeps your funds unlinked."))
    }
    add(ChangePlace("notebook", "Back to your notebook", "The leftover returns to this notebook."))
    for (fw in ui.fundingWallets) {
        add(ChangePlace("wallet:${fw.id}", "Back to ${fw.label}", if (fw.changeAddr.isEmpty()) "The leftover returns to this wallet." else "New address ${fw.changeAddr}"))
    }
    add(ChangePlace("custom", "Custom address…", "Send it to an address you type."))
}

/**
 * The places, and under them what goes with the pick: the field of a custom address with its error, or why the shell
 * refuses the place that is picked. So a refusal is shown once. [detail] is around that part, for whoever scrolls to it.
 */
@Composable
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
internal fun ChangeCard(ui: UiView, view: ChangeView, detail: BringIntoViewRequester, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, fieldModifier: Modifier = Modifier) {
    val picked = effectiveChangeChoice(ui, view)
    OutlinedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.selectableGroup()) {
            for (place in changePlaces(ui, view)) Choice(place, picked == place.key, view.changeDefaultChoice == place.key, dispatch)
        }
        if (picked == "custom") {
            Column(
                Modifier.bringIntoViewRequester(detail).then(fieldModifier).padding(horizontal = 16.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                ChangeAddressField(ui, view, dispatch, input)
            }
        } else if (view.changeError.isNotEmpty()) {
            Text(
                changeErrorInChange(ui, view.changeError),
                Modifier.bringIntoViewRequester(detail).padding(horizontal = 16.dp, vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
                color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
}

@Composable
private fun Choice(place: ChangePlace, selected: Boolean, default: Boolean, dispatch: (Action) -> Unit) {
    ListItem(
        headlineContent = { Text(place.title + if (default) " (default)" else "") },
        supportingContent = { Text(place.line) },
        leadingContent = { RadioButton(selected = selected, onClick = null) },
        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .selectable(selected = selected, role = Role.RadioButton, onClick = { dispatch(Action.Change(ChangeAction.ChangePick(place.key))) })
            .testTag(Ids.CHANGE_PICK),
    )
}

/** The shell says that the typed change address is not one ("Not a valid regtest address."). Its other refusals are whole sentences about the place. */
internal fun isChangeAddressInvalid(error: String): Boolean = error.trimStart().startsWith("Not a valid", ignoreCase = true)

/** The two ways the shell says that the typed address is not one: in Change, and in the status after Sign. */
private val INVALID_ADDRESS = Regex("""(?:not|change address isn't) a valid (\S+) address\.?""", RegexOption.IGNORE_CASE)

/** Why the shell refuses the change, outside Change: an address that is not one with what to do next, anything else as the shell says it. */
internal fun changeErrorWords(error: String): String =
    INVALID_ADDRESS.matchEntire(error.trim())?.let { "This is not a valid ${it.groupValues[1]} address. Check it and paste it again." } ?: error

/** `copy::CHANGE_ADDRESS_EMPTY`: Sign says it of a custom address that is not typed yet. The shell has no [ChangeView.changeError] for that. */
internal const val CHANGE_ADDRESS_EMPTY = "Enter the change address, or choose another place in Change."

/** Sign's status about an address that is not one ("change address isn't a valid regtest address"). */
internal const val CHANGE_ADDRESS_INVALID_AT_SIGN = "change address isn't a valid"

// `copy::OWN_CHANGE`, `copy::EXTERNAL_CHANGE` and `copy::WATCH_CHANGE`: a place the payer cannot send the change to.
internal const val OWN_CHANGE = "The change goes back to the notebook or wallet that pays, or to an address you enter. Choose one of the two in Change."
internal const val EXTERNAL_CHANGE = "The change of an external wallet goes back to that wallet or to an address you enter. Choose one of the two in Change."
internal const val WATCH_CHANGE = "The change of a watch-only notebook goes back to that notebook. Choose it in Change."

/**
 * [error] as Change itself says it. The user is there already, so a refused place says who pays and where that payer can
 * send the leftover. [payFrom], [external], [mixed] and [watchOnly] are what the shell says of the payer, [label] is the
 * name of the external wallet in [payFrom]. When they do not name one payer for certain, or several pay, none is named.
 * An address that is not one, and a refusal not known here, are as in [changeErrorWords].
 */
internal fun changeErrorInChange(error: String, payFrom: String, external: Boolean, mixed: Boolean, watchOnly: Boolean, label: String): String {
    if (error != OWN_CHANGE && error != EXTERNAL_CHANGE && error != WATCH_CHANGE) return changeErrorWords(error)
    // The shell refuses a typed address of a watch-only notebook too, also when it says OWN_CHANGE of another place.
    val onlyBack = error == WATCH_CHANGE || (error == OWN_CHANGE && watchOnly && !external)
    val payer = when {
        mixed -> null
        error == EXTERNAL_CHANGE -> label.takeIf { external && it.isNotBlank() }
        external -> null
        payFrom == "notebook" -> "This notebook"
        payFrom == "spending" && !onlyBack -> "The spending wallet"
        else -> null
    }
    return when {
        onlyBack && payer != null -> "$payer pays this note. Send the leftover back to it."
        onlyBack -> "Send the leftover back to this notebook."
        payer != null -> "$payer pays this note. Send the leftover back to it, or to an address you type."
        else -> "Send the leftover back to the wallet that pays, or to an address you type."
    }
}

internal fun changeErrorInChange(ui: UiView, error: String): String = changeErrorInChange(
    error, ui.payFrom, ui.fundExternal, ui.mixedLinkageHint, ui.watchOnly,
    ui.fundingWallets.firstOrNull { "wallet:${it.id}" == ui.payFrom }?.label.orEmpty(),
)

/** Whether [status] is one of Sign's refusals of the change, in force or not. The one place that knows them. */
private fun isChangeRefusalText(status: String): Boolean =
    status == CHANGE_ADDRESS_EMPTY || status == OWN_CHANGE || status == EXTERNAL_CHANGE || status == WATCH_CHANGE || status.startsWith(CHANGE_ADDRESS_INVALID_AT_SIGN)

/** Nothing in the address field, as the shell reads it (`normalize_addr`): blanks, or a "bitcoin:" without an address. */
private fun noAddressTyped(address: String): Boolean =
    address.trim().removePrefix("bitcoin:").removePrefix("BITCOIN:").substringBefore('?').isBlank()

/**
 * Whether [status] is the shell's refusal of the change as it is now: [error] is what Change says of it
 * ([ChangeView.changeError]), [choice] and [address] are the pick and the typed address.
 */
internal fun isChangeRefusal(status: String, error: String, choice: String, address: String): Boolean = when {
    status.isEmpty() -> false
    status == CHANGE_ADDRESS_EMPTY -> choice == "custom" && noAddressTyped(address)
    status.startsWith(CHANGE_ADDRESS_INVALID_AT_SIGN) -> isChangeAddressInvalid(error)
    else -> status == error
}

/**
 * The status to show. The shell keeps Sign's refusal of the change when the change is put right after it: such a line is
 * no longer true and is left out. Any other status is shown as it is.
 */
internal fun liveStatus(status: String, error: String, choice: String, address: String): String =
    if (isChangeRefusalText(status) && !isChangeRefusal(status, error, choice, address)) "" else status

internal fun liveStatus(ui: UiView, change: ChangeView): String = liveStatus(ui.status, change.changeError, ui.changeChoice, ui.changeAddress)

/** [liveStatus] on the page that has the Change section: a refusal which that section shows itself ([error]) is not said twice. */
internal fun statusBesideChange(status: String, error: String, choice: String, address: String): String =
    if (error.isNotEmpty() && isChangeRefusal(status, error, choice, address)) "" else liveStatus(status, error, choice, address)

internal fun statusBesideChange(ui: UiView, change: ChangeView): String = statusBesideChange(ui.status, change.changeError, ui.changeChoice, ui.changeAddress)
