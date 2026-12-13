package com.byteapps.graffito.ui.screens

import uniffi.graffito_shell.SenderItem

/** Whether a sender label is only the shell's short form of the address (no contact name behind it). */
fun isAddressLabel(label: String, address: String): Boolean {
    if (label.isEmpty() || label == address) return true
    val head = label.substringBefore('…', "")
    val tail = label.substringAfter('…', "")
    return label.contains('…') && address.startsWith(head) && address.endsWith(tail)
}

/**
 * The name the shell's sender list has for an address (a contact, or "Self . notebook"), or
 * null when the list only knows the address. The sender key is the address.
 */
fun nameForAddress(senders: List<SenderItem>, address: String): String? {
    val label = senders.firstOrNull { it.key == address }?.label ?: return null
    return if (isAddressLabel(label, address)) null else displaySender(label)
}

/** "Self · Daily notes" reads "My notebook"; any other label is shown as the shell gives it. */
fun displaySender(label: String): String =
    if (label.startsWith("Self · ") && !label.startsWith("Self · account")) "My notebook" else label

/** 214540 -> "214,540" for a block height the shell hands over as plain digits. */
fun groupDigits(n: String): String =
    if (n.isNotEmpty() && n.all { it.isDigit() }) n.reversed().chunked(3).joinToString(",").reversed() else n
