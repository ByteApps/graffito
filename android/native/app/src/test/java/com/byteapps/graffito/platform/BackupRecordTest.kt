package com.byteapps.graffito.platform

import java.io.File
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The golden vectors that Rust's reader is held to as well (`backup_record/tests.rs`). */
class BackupRecordTest {
    private fun unhex(text: String): ByteArray =
        if (text == "-") ByteArray(0) else text.chunked(2).map { it.toInt(16).toByte() }.toByteArray()

    private val lines = File("../../../graffito-platform/tests/vectors/backup-records.txt").readLines()
        .filter { !it.startsWith("#") }.map { it.split(" ") }

    @Test fun everyRecordIsReadAsRustReadsIt() {
        val kinds = mapOf(
            "key" to BackupRecord.KEY, "cleared" to BackupRecord.CLEARED,
            "damaged" to BackupRecord.DAMAGED, "foreign" to BackupRecord.FOREIGN,
        )
        val records = lines.filter { it[0] == "record" }
        assertTrue("${records.size} vectors", records.size >= 30)
        val tokens = lines.filter { it[0] == "token" }.associate { it[1] to it[2] }
        for ((_, name, kind, none, hex) in records) {
            // A damaged one is named by a token too: it may be of a later format.
            val id = if (kind == "damaged") tokens.getValue(name) else none
            val record = unhex(hex)
            val out = ByteArray(BackupRecord.ID_BYTES) { 7 }
            assertEquals(name, kinds.getValue(kind), BackupRecord.peek(record, out))
            assertArrayEquals(name, if (id == "-") ByteArray(BackupRecord.ID_BYTES) else unhex(id), out)
            assertArrayEquals("$name: reading changes nothing", unhex(hex), record)
        }
    }

    /** What Rust writes for each kind of key reads back with its id. */
    @Test fun everyRecordRustWritesIsAKey() {
        val keys = lines.filter { it[0] == "key" }
        assertTrue("${keys.size} vectors", keys.size >= 9)
        for ((_, name, _, id, hex) in keys) {
            val out = ByteArray(BackupRecord.ID_BYTES)
            assertEquals(name, BackupRecord.KEY, BackupRecord.peek(unhex(hex), out))
            assertArrayEquals(name, unhex(id), out)
        }
    }
}
