package com.byteapps.graffito.platform

import android.app.KeyguardManager
import android.content.Context
import android.os.Looper
import com.google.android.gms.auth.blockstore.Blockstore
import com.google.android.gms.auth.blockstore.RetrieveBytesRequest
import com.google.android.gms.auth.blockstore.StoreBytesData
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.GoogleApiAvailability
import com.google.android.gms.common.api.ApiException
import com.google.android.gms.tasks.Task

/**
 * The Google Block Store calls behind the cloud backup of the key, for Rust alone (`block_store_jni.rs` in
 * graffito-platform, which finds this class and its static methods by name and signature:
 * its test `block_store_bridge_contract.rs` compares the two). Compiled only with the Gradle property `graffito.blockStore`.
 *
 * Nothing runs until the first call, and every call blocks: the backup worker makes them, never the main thread
 * and never the launch path. [BlockStoreCore] has the rules for waiting, for holding a store and for wiping.
 */
internal object BlockStoreBridge {
    private var core: BlockStoreCore? = null

    @Synchronized
    private fun core(context: Context): BlockStoreCore = core ?: BlockStoreCore(
        PlayBlockStore(context.applicationContext ?: context, BackupRecord.ENTRY),
        onMainThread = { Looper.getMainLooper().isCurrentThread },
    ).also { core = it }

    @JvmStatic fun screenLock(context: Context): Int = safely { core(context).screenLock() }

    @JvmStatic fun endToEnd(context: Context): Int = safely { core(context).endToEnd() }

    @JvmStatic fun peek(context: Context, id: ByteArray): Int = safely { core(context).peek(id) }

    @JvmStatic fun holds(context: Context, expected: ByteArray): Int = safely { core(context).holds(expected) }

    @JvmStatic fun read(context: Context, status: IntArray): ByteArray? {
        status[0] = Answer.FAILED
        return try {
            core(context).read(status)
        } catch (e: Exception) {
            null
        }
    }

    @JvmStatic fun store(context: Context, record: ByteArray, cloud: Boolean): Int =
        safely { coreOrWipe(context, record).store(record, cloud) }

    /** The core wipes [record]; without one it is wiped here, as nothing has it yet. */
    private fun coreOrWipe(context: Context, record: ByteArray): BlockStoreCore = try {
        core(context)
    } catch (e: Throwable) {
        record.fill(0)
        throw e
    }

    @JvmStatic fun lateStore(context: Context): Int = safely { core(context).lateStore() }

    @JvmStatic fun nudge(context: Context) {
        safely { core(context).nudge().let { Answer.OK } }
    }

    /**
     * Nothing thrown leaves for Rust, errors included, and its text goes nowhere: Rust takes a call that threw for
     * one that never got here, and wipes the array a store may still have to read.
     */
    private inline fun safely(call: () -> Int): Int = try {
        call()
    } catch (e: Throwable) {
        Answer.FAILED
    }
}

/** Block Store itself, for the entry [name]. */
internal class PlayBlockStore(private val context: Context, private val name: String) : BlockStoreClient {
    private val client by lazy { Blockstore.getClient(context) }

    override fun playServices(): Boolean =
        GoogleApiAvailability.getInstance().isGooglePlayServicesAvailable(context) == ConnectionResult.SUCCESS

    override fun screenLock(): Boolean = context.getSystemService(KeyguardManager::class.java).isDeviceSecure

    override fun endToEnd(done: (Int, Boolean) -> Unit) =
        client.isEndToEndEncryptionAvailable.whenEnded { status, yes -> done(status, yes == true) }

    override fun store(record: ByteArray, cloud: Boolean, done: (Int) -> Unit) {
        val data = StoreBytesData.Builder().setKey(name).setBytes(record).setShouldBackupToCloud(cloud).build()
        client.storeBytes(data).whenEnded { status, _ -> done(status) }
    }

    override fun read(done: (Int, ByteArray?) -> Unit) {
        val request = RetrieveBytesRequest.Builder().setKeys(listOf(name)).build()
        // `bytes` is asked for once: the array that is looked at is the one that is wiped.
        client.retrieveBytes(request).whenEnded { status, found -> done(status, found?.blockstoreDataMap?.get(name)?.bytes) }
    }

    /**
     * A COMPLETION listener: it also runs for a failure and a cancel, which have to wipe the array and end the hold
     * too. On the thread the answer comes on: the default is the main thread.
     */
    private fun <T> Task<T>.whenEnded(done: (Int, T?) -> Unit) {
        addOnCompleteListener({ it.run() }) { task ->
            if (task.isSuccessful) {
                done(Answer.OK, task.result)
            } else {
                done((task.exception as? ApiException)?.let { Answer.ofStatus(it.statusCode) } ?: Answer.FAILED, null)
            }
        }
    }
}
