package com.byteapps.graffito

import android.content.Context

/**
 * Entry point of the `graffito_ffi` JNI export `nativeInit`: hands the
 * Application context to the Rust core (ndk-context + data directory for the
 * keystore backend). Must run before the first bridge call that touches
 * platform storage; [GraffitoApplication.onCreate] does it.
 */
object NativeBridge {
    init {
        System.loadLibrary("graffito_ffi")
    }

    @JvmStatic
    external fun nativeInit(context: Context)
}
