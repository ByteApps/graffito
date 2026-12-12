plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "com.byteapps.graffito"
    // Compose 1.13 requires compiling against API 37.1; targetSdk stays 36.
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }

    defaultConfig {
        // Spike id; the shipping app keeps com.byteapps.graffito.
        applicationId = "com.byteapps.graffito.dev"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.0.1"
        ndk { abiFilters += "arm64-v8a" }
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildFeatures { compose = true }

    packaging {
        jniLibs { useLegacyPackaging = false } // page-aligned, mmap'd from the APK
    }
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.core.ktx)
    implementation(libs.lifecycle.viewmodel.compose)
    implementation(libs.lifecycle.runtime.compose)
    implementation("${libs.jna.get()}@aar")

    androidTestImplementation(platform(libs.compose.bom))
    androidTestImplementation(libs.compose.ui.test.junit4)
    androidTestImplementation(libs.androidx.test.ext.junit)
    androidTestImplementation(libs.androidx.test.runner)
    debugImplementation(libs.compose.ui.test.manifest)
}

// Release guard: a .so built with graffito-ffi's `test-hooks` feature carries
// this marker string (scripts/build-bridge.sh --android --test-hooks). Debug
// and androidTest builds may use such a .so; no release variant may.
val verifyNoTestHooksRelease by tasks.registering {
    group = "verification"
    description = "Fails if a jniLibs .so contains the graffito-ffi test-hooks marker."
    val libs = fileTree("src/main/jniLibs") { include("**/*.so") }
    inputs.files(libs)
    doLast {
        val marker = "graffito-ffi:test-hooks=on".toByteArray(Charsets.US_ASCII)
        val bad = libs.files.filter { f ->
            val b = f.readBytes()
            (0..b.size - marker.size).any { i -> marker.indices.all { b[i + it] == marker[it] } }
        }
        if (bad.isNotEmpty()) {
            throw GradleException(
                "Release build refused: ${bad.joinToString { it.name }} was built with the " +
                    "graffito-ffi test-hooks feature. Rebuild it with scripts/build-bridge.sh --android " +
                    "(without --test-hooks)."
            )
        }
    }
}

// Every release packaging path depends on the guard.
tasks.configureEach {
    if (name.contains("Release") &&
        (name.startsWith("merge") || name.startsWith("package") || name.startsWith("assemble") ||
            name.startsWith("bundle") || name.startsWith("strip"))
    ) {
        dependsOn(verifyNoTestHooksRelease)
    }
}
