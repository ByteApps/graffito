package com.byteapps.graffito.ui.screens

/**
 * The shell's note detail text is one string: the body, a blank line, then
 * `id:`, `kind:`, `txids:`, `height:` and optional `from:` / `to:` lines
 * (graffito-shell `format_note_detail`). This splits it for the header and
 * status line. Contract request: structured fields (sender label, time, body, status).
 */
data class NoteParts(
    val body: String,
    val received: Boolean,
    val directed: Boolean,
    val private: Boolean,
    val height: String,
    val from: String,
    /** Recipient addresses of a directed note, in the shell's order (empty when not directed). */
    val to: List<String> = emptyList(),
) {
    /** Confirmed block height, or null while the note is unconfirmed. */
    val block: String? get() = height.takeIf { it.isNotEmpty() && it != "unconfirmed" }

    companion object {
        private const val MARK = "\n\nid: "

        fun parse(detail: String): NoteParts {
            val i = detail.lastIndexOf(MARK)
            if (i < 0) return NoteParts(detail, received = false, directed = false, private = false, height = "", from = "")
            val rest = detail.substring(i + MARK.length).lines()
            fun field(name: String) = rest.firstOrNull { it.startsWith("$name: ") }?.substringAfter(": ") ?: ""
            val kind = field("kind")
            // "to: addr" for one recipient; "to (N): a" then one indented address per line for several.
            val toAt = rest.indexOfFirst { it.startsWith("to: ") || it.startsWith("to (") }
            val to = if (toAt < 0) emptyList() else buildList {
                add(rest[toAt].substringAfter(": ").trim())
                for (l in rest.drop(toAt + 1)) if (l.startsWith("    ")) add(l.trim()) else break
            }.filter { it.isNotEmpty() }
            return NoteParts(
                body = detail.substring(0, i),
                received = kind.startsWith("received"),
                directed = "directed" in kind,
                private = "private" in kind,
                height = field("height"),
                from = field("from"),
                to = to,
            )
        }
    }
}

/** The note's status as the shell words it: the list row's badge when the row is known, else the height line. */
fun noteStatusWord(rowBadge: String?, parts: NoteParts): String = when (rowBadge) {
    "confirmed" -> "Confirmed"
    "pending" -> "Pending"
    "orphaned" -> "Orphaned"
    else -> if (parts.block != null) "Confirmed" else "Pending"
}
