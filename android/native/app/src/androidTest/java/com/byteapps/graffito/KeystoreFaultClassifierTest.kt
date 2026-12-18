package com.byteapps.graffito

import android.security.keystore.KeyPermanentlyInvalidatedException
import java.security.UnrecoverableKeyException
import javax.crypto.AEADBadTagException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.BeforeClass
import org.junit.Test
import uniffi.graffito_ffi.testHooksEnabled

/**
 * The keystore backend's exception classifier (graffito-platform `classify_throwable`, step 0 of
 * plans/PLAN-graffito-android-keystore-hardening.md) on REAL Java throwables, through a JNI entry that exists only
 * in a test-hooks build. Host tests cover the decision table; only this proves the class names the Rust side looks up
 * are the real ones (a misspelt constant would read every exception as "other" and silently disable key-lost).
 *
 * "Key lost" must be positively established: only a KeyPermanentlyInvalidatedException (directly or anywhere in the
 * cause chain) is "lost"; a bare UnrecoverableKeyException is ambiguous (transient keystore errors throw it too) and
 * stays a generic failure.
 */
class KeystoreFaultClassifierTest {
    companion object {
        @JvmStatic external fun nativeClassify(t: Throwable): String

        @BeforeClass @JvmStatic fun loadLibrary() {
            assertTrue("test build must have the test-hooks feature", testHooksEnabled())
            val bridge: Any = NativeBridge // its init block loads libgraffito_ffi
            check(bridge === NativeBridge)
        }
    }

    @Test fun permanentlyInvalidatedIsKeyLost() {
        assertEquals("key-lost:invalidated", nativeClassify(KeyPermanentlyInvalidatedException("test")))
    }

    @Test fun aWrappedInvalidationIsKeyLost() {
        assertEquals("key-lost:invalidated", nativeClassify(RuntimeException("wrapper", KeyPermanentlyInvalidatedException("test"))))
        // An UnrecoverableKeyException whose cause is the invalidation: the chain decides, not the top class.
        val wrapped = UnrecoverableKeyException("wrapper").apply { initCause(KeyPermanentlyInvalidatedException("test")) }
        assertEquals("key-lost:invalidated", nativeClassify(wrapped))
    }

    @Test fun aBareUnrecoverableKeyIsAGenericFailureNotKeyLost() {
        assertEquals("failed", nativeClassify(UnrecoverableKeyException("test")))
    }

    /** Negative controls: a bad GCM tag and an unrelated exception are generic failures. */
    @Test fun otherExceptionsAreGenericFailures() {
        assertEquals("failed", nativeClassify(AEADBadTagException("test")))
        assertEquals("failed", nativeClassify(RuntimeException("test", IllegalStateException("inner"))))
    }
}
