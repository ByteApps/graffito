# Graffito native Android (M0 spike)

Jetpack Compose app over the UniFFI bridge (`graffito-ffi`). It mirrors the
SwiftUI spike in `apple/`. `../play` is the shipping Slint packaging and is
untouched.

The spike uses application id `com.byteapps.graffito.dev`; the namespace is
`com.byteapps.graffito`. ABI: arm64-v8a only. Build tools: AGP 9.5.3, Gradle
9.9.4, Kotlin 2.5.0, Compose BOM 2026.12.00 (versions in
`gradle/libs.versions.toml`).

## Prerequisites

- JDK 21, Android SDK with platform 37.1 (Compose 1.13 compiles against it; targetSdk is 36), build-tools 36.1.0, NDK 28.2.13676358
- Rust with `cargo-ndk` and the `aarch64-linux-android` target
- `ANDROID_HOME` and `ANDROID_NDK_HOME` set (no `local.properties` needed)
- An arm64 emulator or device (AVD `Pixel_6_API_36` works)

## Build the bridge

From the repository root:

    scripts/build-bridge.sh --android   # jniLibs/arm64-v8a/libgraffito_ffi.so + Kotlin bindings
    scripts/build-bridge.sh --check     # bindings in git match the Rust source

The `.so` is gitignored; the generated bindings
(`app/src/main/java/uniffi/graffito_ffi/graffito_ffi.kt`) are committed.

## Build and run

    cd android/native
    ./gradlew :app:assembleDebug :app:assembleDebugAndroidTest
    ./gradlew :app:installDebug          # to the attached device

## Test

Start an emulator (headless is fine), then:

    ANDROID_SERIAL=emulator-5580 ./gradlew :app:connectedDebugAndroidTest

`BridgeRoundTripTest` taps Increment, types the BIP-39 test vector and
asserts the counter and the "mnemonic" format label. It also saves a
screenshot; with `android.enableAdditionalTestOutput=true` AGP pulls it into
`app/build/outputs/connected_android_test_additional_output/`.
