package com.byteapps.graffito.platform

import java.security.MessageDigest

/**
 * What the Block Store entry holds, told from its bytes alone. The key text in it never becomes a `String` here
 * and is never copied: only the kind and a hash leave [peek]. The format is Rust's (`backup_record.rs` in
 * graffito-platform, which also writes it); both read `graffito-platform/tests/vectors/backup-records.txt` in
 * their tests and must agree.
 */
internal object BackupRecord {
    /** The name of the one entry. */
    const val ENTRY = "graffito.identity"

    /** The most the name and the record may take together. */
    private const val MAX_BYTES = 1024

    const val NONE = 0
    const val KEY = 1
    const val CLEARED = 2
    const val DAMAGED = 3
    const val FOREIGN = 4

    const val ID_BYTES = 16

    private val FIRST_LINE = "graffito-backup-v1\n".toByteArray(Charsets.US_ASCII)
    private val CLEARED_LINE = "cleared\n".toByteArray(Charsets.US_ASCII)
    private val ID_LABEL = "id=".toByteArray(Charsets.US_ASCII)
    private val ID_DOMAIN = "graffito-backup-id-v1".toByteArray(Charsets.US_ASCII)
    private val FOREIGN_DOMAIN = "graffito-backup-foreign-v1".toByteArray(Charsets.US_ASCII)
    private val ID_AT = FIRST_LINE.size + ID_LABEL.size
    private val HEADER = ID_AT + 2 * ID_BYTES + 1

    /** The kind of [record]; for [KEY] its id and for [FOREIGN] and [DAMAGED] its token go into [id]. */
    fun peek(record: ByteArray, id: ByteArray): Int {
        id.fill(0)
        if (!has(record, 0, FIRST_LINE)) {
            hash(FOREIGN_DOMAIN, record, 0, id)
            return FOREIGN
        }
        if (record.size == FIRST_LINE.size + CLEARED_LINE.size && has(record, FIRST_LINE.size, CLEARED_LINE)) return CLEARED
        return if (isKey(record, id)) KEY else DAMAGED.also { hash(FOREIGN_DOMAIN, record, 0, id) }
    }

    private fun isKey(record: ByteArray, id: ByteArray): Boolean {
        if (record.size <= HEADER || ENTRY.length + record.size > MAX_BYTES) return false
        if (!has(record, FIRST_LINE.size, ID_LABEL) || record[HEADER - 1] != NEWLINE) return false
        if (!isCanonical(record)) return false
        hash(ID_DOMAIN, record, HEADER, id)
        for (i in 0 until ID_BYTES) {
            if (digit(record[ID_AT + 2 * i]) != (id[i].toInt() shr 4 and 15)) return false
            if (digit(record[ID_AT + 2 * i + 1]) != (id[i].toInt() and 15)) return false
        }
        return true
    }

    /** Whether the key text is spelled as Rust's `canonical_key_text` leaves it. */
    private fun isCanonical(record: ByteArray): Boolean {
        var upper = false
        var space = false
        var hex = record.size - HEADER == 64
        for (i in HEADER until record.size) {
            val b = record[i].toInt()
            if (b < 0x20 || b > 0x7e) return false // a byte from 0x80 up is negative
            if (b == SPACE) {
                if (i == HEADER || i == record.size - 1 || record[i - 1].toInt() == SPACE) return false
                space = true
            }
            if (b in 0x41..0x5a) upper = true
            if (b !in 0x30..0x39 && b !in 0x41..0x46 && b !in 0x61..0x66) hex = false
        }
        return !(upper && (space || hex))
    }

    private fun has(record: ByteArray, at: Int, part: ByteArray): Boolean =
        record.size >= at + part.size && part.indices.all { record[at + it] == part[it] }

    private fun digit(b: Byte): Int = when (val c = b.toInt()) {
        in 0x30..0x39 -> c - 0x30
        in 0x61..0x66 -> c - 0x61 + 10
        else -> -1
    }

    private fun hash(domain: ByteArray, record: ByteArray, from: Int, out: ByteArray) {
        val sha = MessageDigest.getInstance("SHA-256")
        sha.update(domain)
        sha.update(0.toByte())
        sha.update(record, from, record.size - from)
        sha.digest().copyInto(out, 0, 0, ID_BYTES)
    }

    private const val NEWLINE = '\n'.code.toByte()
    private const val SPACE = 0x20
}
