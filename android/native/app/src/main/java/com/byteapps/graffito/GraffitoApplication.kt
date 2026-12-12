package com.byteapps.graffito

import android.app.Application
import uniffi.graffito_ffi.contractVersion

/** The bridge contract this app was written against (docs/plans/native-ui-contracts.md). */
const val EXPECTED_CONTRACT_VERSION = 1u

class GraffitoApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        NativeBridge.nativeInit(this)
        check(contractVersion() == EXPECTED_CONTRACT_VERSION) {
            "bridge contract ${contractVersion()}, app expects $EXPECTED_CONTRACT_VERSION"
        }
    }
}
