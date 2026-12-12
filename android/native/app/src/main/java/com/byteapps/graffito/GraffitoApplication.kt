package com.byteapps.graffito

import android.app.Application

class GraffitoApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        NativeBridge.nativeInit(this)
    }
}
