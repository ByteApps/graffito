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

/** An address as the lists show it: the first eight and the last six characters. */
fun shortAddress(address: String): String =
    if (address.length <= 16) address else address.take(8) + "…" + address.takeLast(6)

/** The shorter form for the largest font sizes: first 6, "…", last 4. */
fun shortAddressCompact(address: String): String =
    if (address.length <= 11) address else address.take(6) + "…" + address.takeLast(4)

/**
 * Who a note is from, from the structured fields (never from a display string): "You" for an
 * own note, the notebook or contact name when the shell has one, else the short address, else
 * "Unknown sender".
 */
fun senderName(kind: uniffi.graffito_shell.SenderKind, label: String, address: String): String = when (kind) {
    uniffi.graffito_shell.SenderKind.OWN -> "You"
    uniffi.graffito_shell.SenderKind.SELF_OTHER -> displaySender(label.ifEmpty { "Self" })
    uniffi.graffito_shell.SenderKind.CONTACT -> label.ifEmpty { shortAddress(address) }
    uniffi.graffito_shell.SenderKind.ADDRESS -> shortAddress(address)
    uniffi.graffito_shell.SenderKind.UNKNOWN -> "Unknown sender"
}

/** A sender as the sheet and chip name it: an address-only label (the shell's own short form) goes through [shortAddress], like every row. */
fun senderItemName(s: SenderItem): String =
    if (isAddressLabel(s.label, s.key)) shortAddress(s.key) else displaySender(s.label)

/** The status word for a note or transaction row, from the typed status. */
fun statusWord(s: uniffi.graffito_shell.NoteStatus): String = when (s) {
    uniffi.graffito_shell.NoteStatus.PENDING -> "Pending"
    uniffi.graffito_shell.NoteStatus.CONFIRMED -> "Confirmed"
    uniffi.graffito_shell.NoteStatus.ORPHANED -> "Can't be published"
    uniffi.graffito_shell.NoteStatus.DROPPED -> "Dropped"
}

/**
 * A row's time: "Today, 9:41 AM", "Yesterday", the weekday within the last week, the month and day
 * this year, else with the year. Empty for 0 (unknown: a received unconfirmed note has no time). [nowMs] and [zone] are
 * parameters so a test can pin them.
 */
fun formatNoteTime(
    unix: Long, nowMs: Long = System.currentTimeMillis(), zone: java.time.ZoneId = java.time.ZoneId.systemDefault(),
): String {
    if (unix <= 0L) return ""
    val t = java.time.Instant.ofEpochSecond(unix).atZone(zone)
    val today = java.time.Instant.ofEpochMilli(nowMs).atZone(zone).toLocalDate()
    val day = t.toLocalDate()
    return when {
        day == today -> "Today, " + java.time.format.DateTimeFormatter.ofLocalizedTime(java.time.format.FormatStyle.SHORT).format(t)
        day == today.minusDays(1) -> "Yesterday"
        // Within the last week: the weekday ("Tue").
        !day.isAfter(today) && day.isAfter(today.minusDays(7)) -> java.time.format.DateTimeFormatter.ofPattern("EEE").format(t)
        day.year == today.year -> java.time.format.DateTimeFormatter.ofPattern("MMM d").format(t)
        else -> java.time.format.DateTimeFormatter.ofPattern("MMM d, yyyy").format(t)
    }
}

/** The full date and time for the note detail header; empty for 0. */
fun formatNoteDateTime(unix: Long, zone: java.time.ZoneId = java.time.ZoneId.systemDefault()): String {
    if (unix <= 0L) return ""
    return java.time.format.DateTimeFormatter.ofLocalizedDateTime(java.time.format.FormatStyle.MEDIUM, java.time.format.FormatStyle.SHORT)
        .format(java.time.Instant.ofEpochSecond(unix).atZone(zone))
}

/** Where a link opens, so the web viewer and the block explorer are worded by one rule. */
enum class LinkTarget(val noun: String) { WEB_VIEWER("web viewer"), EXPLORER("explorer") }

/** The one label for an "open this elsewhere" control: menu item text and icon description alike. */
fun openLinkLabel(target: LinkTarget): String = "Open in ${target.noun}"

/** "-1,234 sats" for an amount the notebook paid (the contract's amounts are never positive); empty for 0 (unknown). */
fun formatSatsPaid(amount: Long): String {
    if (amount == 0L) return ""
    val digits = Math.abs(amount).toString().reversed().chunked(3).joinToString(",").reversed()
    return "${if (amount < 0) "−" else "+"}$digits sats"
}
