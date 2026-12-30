plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// Google Block Store, the cloud backup of the key. OFF: no build sets this property, and without it neither the
// class that calls Block Store nor Google's library is in the app. `-Pgraffito.blockStore=true` puts them in;
// the bridge needs its `block-store` feature as well (scripts/build-bridge.sh --block-store). No release variant
// builds with either (verifyNoTestHooksRelease). Each line of code that names it is pinned in
// scripts/check-key-review.py (SWITCH_LINES), so switching it on takes a key review.
val blockStore = providers.gradleProperty("graffito.blockStore").orNull == "true"

android {
    namespace = "com.byteapps.graffito"
    // Compose 1.13 requires compiling against API 37.1; targetSdk stays 36.
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }

    defaultConfig {
        // Spike id; the shipping app keeps com.byteapps.graffito.
        applicationId = "com.byteapps.graffito.dev"
        // Android 14 (Sal, 2026-12-18: "yes, set the minimum to Android 14"): the versions still getting
        // security fixes, and every one has setRecentsScreenshotEnabled, so Recents is always blank.
        minSdk = 34
        targetSdk = 36
        versionCode = 1
        versionName = "0.0.1"
        // arm64-v8a only (the shipped device ABI). CI's x86_64 emulator
        // passes -Pgraffito.abis=x86_64 (see .github/workflows/ci.yml).
        ndk { abiFilters += (providers.gradleProperty("graffito.abis").orNull ?: "arm64-v8a").split(",") }
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildFeatures { compose = true }

    packaging {
        jniLibs { useLegacyPackaging = false } // page-aligned, mmap'd from the APK
    }

    // The launcher icon: the same resources the Play build and cargo-apk use
    // (assets/icon/android/res, made by scripts/gen-icon-assets.sh), not a copy.
    sourceSets.getByName("main").res.srcDir("../../../assets/icon/android/res")

    // The parts of the backup that need no library are tested in every build: without the property they are
    // compiled into the unit tests alone.
    sourceSets.getByName(if (blockStore) "main" else "test").kotlin.srcDir("src/blockStoreCore/java")
    if (blockStore) {
        sourceSets.getByName("main").kotlin.srcDir("src/blockStore/java")
        sourceSets.getByName("androidTest").kotlin.srcDir("src/androidTestBlockStore/java")
    }
}

// The androidTest SecretRedactionTest scans the app's own sources for raw
// wire secret types; ship them (minus the one file allowed to name them) as
// test assets.
val copyAppSourcesForContract by tasks.registering(Copy::class) {
    from("src/main/java/com/byteapps/graffito")
    exclude("RedactedSecret.kt")
    into(layout.buildDirectory.dir("generated/appSourcesForContract/app-sources"))
}
android.sourceSets.getByName("androidTest").assets.srcDir(layout.buildDirectory.dir("generated/appSourcesForContract").get().asFile)
tasks.configureEach {
    if (name.startsWith("merge") && name.endsWith("AndroidTestAssets")) dependsOn(copyAppSourcesForContract)
}

// The FlowSpecTest reads the flow specs and the checked-in identifier list
// from graffito-shell as test assets.
val copyFlowSpecsForContract by tasks.registering(Copy::class) {
    from("../../../graffito-shell/flows") { into("flow-specs/flows") }
    from("../../../graffito-shell/tests/snapshots/ids.txt") { into("flow-specs") }
    into(layout.buildDirectory.dir("generated/flowSpecsForContract"))
}
android.sourceSets.getByName("androidTest").assets.srcDir(layout.buildDirectory.dir("generated/flowSpecsForContract").get().asFile)
tasks.configureEach {
    if (name.startsWith("merge") && name.endsWith("AndroidTestAssets")) dependsOn(copyFlowSpecsForContract)
}

// Unit tests read the shell's source (AuthWordsTest: copy.rs, app/boot_keys.rs, app/screens/settings.rs). Declared, or
// Gradle would call the tests up to date after a change there. The whole folder: a new test may read another file.
tasks.withType<Test>().configureEach {
    inputs.dir("../../../graffito-shell/src").withPropertyName("shellSources").withPathSensitivity(PathSensitivity.RELATIVE)
    // BackupRulesTest: what may leave the phone.
    inputs.files("src/main/AndroidManifest.xml", "src/main/res/xml").withPropertyName("backupRules").withPathSensitivity(PathSensitivity.RELATIVE)
    // BackupRecordTest: the golden vectors it shares with Rust.
    inputs.file("../../../graffito-platform/tests/vectors/backup-records.txt").withPropertyName("backupVectors")
        .withPathSensitivity(PathSensitivity.RELATIVE)
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.compose.material.icons.core) // version from the BOM
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.core.ktx)
    implementation(libs.lifecycle.viewmodel.compose)
    implementation(libs.lifecycle.runtime.compose)
    implementation("${libs.jna.get()}@aar")
    // The QR scanner: CameraX preview + luma analysis frames (decoded in Rust; no ML Kit, no Play Services).
    implementation(libs.camerax.core)
    implementation(libs.camerax.camera2)
    implementation(libs.camerax.lifecycle)
    implementation(libs.camerax.view)

    if (blockStore) {
        implementation(libs.play.services.auth.blockstore)
        implementation(libs.play.services.base) // GoogleApiAvailability
    }

    testImplementation(libs.junit)

    androidTestImplementation(platform(libs.compose.bom))
    androidTestImplementation(libs.compose.ui.test.junit4)
    androidTestImplementation(libs.androidx.test.ext.junit)
    androidTestImplementation(libs.androidx.test.runner)
    debugImplementation(libs.compose.ui.test.manifest)
}

// Release guard: a .so built with graffito-ffi's `test-hooks` feature carries
// this marker string (scripts/build-bridge.sh --android --test-hooks). Debug
// and androidTest builds may use such a .so; no release variant may. The same
// for the cloud backup, in the .so or by the property, wherever that is set.
val verifyNoTestHooksRelease by tasks.registering {
    group = "verification"
    description = "Fails if a jniLibs .so contains the graffito-ffi test-hooks marker, or with Block Store on."
    val libs = fileTree("src/main/jniLibs") { include("**/*.so") }
    inputs.files(libs)
    val blockStoreOn = blockStore
    inputs.property("blockStore", blockStoreOn)
    doLast {
        if (blockStoreOn) throw GradleException("Release build refused: the property graffito.blockStore is on.")
        fun with(text: String): List<File> {
            val marker = text.toByteArray(Charsets.US_ASCII)
            return libs.files.filter { f ->
                val b = f.readBytes()
                (0..b.size - marker.size).any { i -> marker.indices.all { b[i + it] == marker[it] } }
            }
        }
        val blockStoreLibs = with("com/byteapps/graffito/platform/BlockStoreBridge")
        if (blockStoreLibs.isNotEmpty()) throw GradleException("Release build refused: the .so has the block-store feature.")
        val bad = with("graffito-ffi:test-hooks=on")
        if (bad.isNotEmpty()) {
            throw GradleException(
                "Release build refused: ${bad.joinToString { it.name }} was built with the " +
                    "graffito-ffi test-hooks feature. Rebuild it with scripts/build-bridge.sh --android " +
                    "(without --test-hooks)."
            )
        }
    }
}

// Every release packaging path depends on the guard, and preReleaseBuild, which all of the variant's tasks need.
tasks.configureEach {
    if (name.contains("Release") &&
        (name.startsWith("merge") || name.startsWith("package") || name.startsWith("assemble") ||
            name.startsWith("bundle") || name.startsWith("strip") || name.startsWith("pre"))
    ) {
        dependsOn(verifyNoTestHooksRelease)
    }
}
