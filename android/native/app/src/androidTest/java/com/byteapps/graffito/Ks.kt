package com.byteapps.graffito

import android.content.pm.PackageManager
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import androidx.test.platform.app.InstrumentationRegistry
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.SecretKeyFactory
import javax.crypto.spec.GCMParameterSpec

/** The real AndroidKeyStore seen from the test's side, without the Rust backend. */
object Ks {
    private const val TRANSFORM = "AES/GCM/NoPadding"

    val hasStrongBox: Boolean
        get() = InstrumentationRegistry.getInstrumentation().targetContext.packageManager
            .hasSystemFeature(PackageManager.FEATURE_STRONGBOX_KEYSTORE)

    fun store(): KeyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    private fun key(alias: String): SecretKey = store().getKey(alias, null) as SecretKey

    /** A key as every build before StrongBox was requested made it. */
    fun makeOldStyleKey(alias: String) {
        val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        KeyGenerator.getInstance("AES", "AndroidKeyStore").apply { init(spec) }.generateKey()
    }

    /** The level Android reports for [alias], in the words the backend logs. */
    fun level(alias: String): String {
        val info = SecretKeyFactory.getInstance("AES", "AndroidKeyStore").getKeySpec(key(alias), KeyInfo::class.java) as KeyInfo
        return when (info.securityLevel) {
            KeyProperties.SECURITY_LEVEL_STRONGBOX -> "strongbox"
            KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT -> "tee"
            KeyProperties.SECURITY_LEVEL_UNKNOWN_SECURE -> "unknown_secure"
            KeyProperties.SECURITY_LEVEL_SOFTWARE -> "software"
            else -> "unknown"
        }
    }

    /** IV length, IV, ciphertext: the backend's own blob layout. */
    fun seal(alias: String, plain: ByteArray): ByteArray {
        val c = Cipher.getInstance(TRANSFORM).apply { init(Cipher.ENCRYPT_MODE, key(alias)) }
        val ct = c.doFinal(plain)
        return byteArrayOf(c.iv.size.toByte()) + c.iv + ct
    }

    /** Throws AEADBadTagException when the key under [alias] is not the one that sealed [blob]. */
    fun open(alias: String, blob: ByteArray): ByteArray {
        val n = blob[0].toInt()
        val iv = blob.copyOfRange(1, 1 + n)
        return Cipher.getInstance(TRANSFORM)
            .apply { init(Cipher.DECRYPT_MODE, key(alias), GCMParameterSpec(128, iv)) }
            .doFinal(blob, 1 + n, blob.size - 1 - n)
    }
}
