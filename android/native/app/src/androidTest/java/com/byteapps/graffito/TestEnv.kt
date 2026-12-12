package com.byteapps.graffito

import android.accessibilityservice.AccessibilityService
import android.content.Intent
import android.graphics.Bitmap
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File

/** Shared helpers of the instrumented UI tests. */
object TestEnv {
    private val inst get() = InstrumentationRegistry.getInstrumentation()

    fun intent(fixture: String?): Intent =
        Intent(inst.targetContext, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
            .apply { if (fixture != null) putExtra(EXTRA_FIXTURE, fixture) }

    /** Where AGP pulls files from after the run (additionalTestOutput). */
    private fun outDir(): File? =
        InstrumentationRegistry.getArguments().getString("additionalTestOutputDir")?.let { File(it).apply { mkdirs() } }

    /** Whole display (system bars included), as a user sees it. */
    fun screenshot(name: String) {
        val dir = outDir() ?: return
        val bmp = inst.uiAutomation.takeScreenshot() ?: return
        File(dir, name).outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    fun saveBitmap(name: String, bmp: Bitmap) {
        val dir = outDir() ?: return
        File(dir, name).outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    /** The system back gesture/button, as the accessibility global action. */
    fun systemBack() {
        check(inst.uiAutomation.performGlobalAction(AccessibilityService.GLOBAL_ACTION_BACK)) { "back refused" }
    }

    fun shell(cmd: String): String {
        val pfd = inst.uiAutomation.executeShellCommand(cmd)
        return android.os.ParcelFileDescriptor.AutoCloseInputStream(pfd).bufferedReader().use { it.readText() }
    }
}
