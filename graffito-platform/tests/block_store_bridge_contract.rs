//! `block_store_jni.rs` and the Kotlin it calls compile only for Android with the
//! feature and the Gradle property on, and neither compiler sees the other. By
//! source: what one says the other has to say too, and the rules for key bytes that
//! no test here can run.

use std::path::Path;

fn source(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path)).unwrap()
}

fn kotlin(dir: &str, name: &str) -> String {
    source(&format!("android/native/app/src/{dir}/java/com/byteapps/graffito/platform/{name}.kt"))
}

fn jni() -> String {
    source("graffito-platform/src/keychain/block_store_jni.rs")
}

/// Without lines that are comments.
fn code(src: &str) -> String {
    let comment = |l: &&str| !["//", "/*", "*"].iter().any(|c| l.trim_start().starts_with(c));
    src.lines().filter(comment).collect::<Vec<_>>().join("\n")
}

/// Every method Rust calls is there with that signature, and no other is.
#[test]
fn rust_calls_the_methods_that_kotlin_has() {
    let (jni, bridge) = (jni(), kotlin("blockStore", "BlockStoreBridge"));
    assert!(jni.contains("jni_str!(\"com/byteapps/graffito/platform/BlockStoreBridge\")"));
    assert!(bridge.contains("package com.byteapps.graffito.platform\n") && bridge.contains("\ninternal object BlockStoreBridge {"));
    let expected = [
        ("screenLock", "(Landroid/content/Context;)I", "(context: Context): Int"),
        ("endToEnd", "(Landroid/content/Context;)I", "(context: Context): Int"),
        ("peek", "(Landroid/content/Context;[B)I", "(context: Context, id: ByteArray): Int"),
        ("holds", "(Landroid/content/Context;[B)I", "(context: Context, expected: ByteArray): Int"),
        ("read", "(Landroid/content/Context;[I)[B", "(context: Context, status: IntArray): ByteArray?"),
        ("store", "(Landroid/content/Context;[BZ)I", "(context: Context, record: ByteArray, cloud: Boolean): Int"),
        ("lateStore", "(Landroid/content/Context;)I", "(context: Context): Int"),
        ("nudge", "(Landroid/content/Context;)V", "(context: Context)"),
    ];
    let flat = jni.split_whitespace().collect::<Vec<_>>().join(" ");
    for (name, sig, params) in expected {
        let by_number = flat.contains(&format!("number(jni_str!(\"{name}\"))")) && sig == "(Landroid/content/Context;)I";
        assert!(by_number || flat.contains(&format!("jni_str!(\"{name}\"), jni_sig!(\"{sig}\")")), "Rust: {name}");
        assert!(bridge.contains(&format!("@JvmStatic fun {name}{params}")), "Kotlin: {name}");
    }
    assert_eq!(code(&bridge).matches("@JvmStatic").count(), expected.len());
}

/// The numbers of the kinds, errors and late stores.
#[test]
fn both_sides_use_the_same_numbers() {
    let (jni, core, record) = (jni(), kotlin("blockStoreCore", "BlockStoreCore"), kotlin("blockStoreCore", "BackupRecord"));
    for (kt, rs) in [
        ("TIMED_OUT = -1", "-1 => CallError::TimedOut,"),
        ("HELD = -2", "-2 => CallError::Held,"),
        ("NO_PLAY_SERVICES = -3", "-3 => CallError::NoPlayServices,"),
        ("MAIN_THREAD = -4", "// -4: on the main thread"),
        ("FAILED = -5", "-5: no status code"),
        ("SUSPENDED = -6", "-6 => CallError::Suspended,"),
        ("NOT_SUPPORTED = -7", "-7 => CallError::NotSupported,"),
        ("-> -1000 - code", "CallError::Failed(Some(-1000 - code))"),
        ("LATE_NONE = 0", "Ok(0) | Err(CallError::NoPlayServices) => LateStore::None,"),
        ("LATE_PENDING = 1", "_ => LateStore::Pending,"),
        ("LATE_ENDED_WELL = 2", "Ok(2) => LateStore::Ended { well: true },"),
        ("LATE_ENDED_BADLY = 3", "Ok(3) => LateStore::Ended { well: false },"),
    ] {
        assert!(core.contains(kt) && jni.contains(rs), "{kt} / {rs}");
    }
    for (kt, rs) in [
        ("NONE = 0", "0 => Ok(Peek::None),"),
        ("KEY = 1", "1 => Ok(Peek::Key(id)),"),
        ("CLEARED = 2", "2 => Ok(Peek::Cleared),"),
        ("DAMAGED = 3", "3 => Ok(Peek::Damaged(id)),"),
        ("FOREIGN = 4", "4 => Ok(Peek::Foreign(id)),"),
    ] {
        assert!(record.contains(&format!("const val {kt}\n")) && jni.contains(rs), "{kt} / {rs}");
    }
    let name = |src: &str| src.contains("= \"graffito.identity\"");
    assert!(name(&record) && name(&source("graffito-platform/src/keychain/backup_record.rs")));
}

/// A key text never becomes a Java string there, and nothing is written to a log.
#[test]
fn kotlin_logs_nothing_and_makes_no_text_of_bytes() {
    for (dir, name) in [("blockStore", "BlockStoreBridge"), ("blockStoreCore", "BlockStoreCore"), ("blockStoreCore", "BackupRecord")] {
        let src = code(&kotlin(dir, name));
        for bad in ["Log.", "println", "print(", "printStackTrace", "String(", "decodeToString", "toHex", ".message", "joinToString", "toList()"] {
            assert!(!src.contains(bad), "{name}: {bad}");
        }
    }
}

/// Every answer comes through a completion listener that runs where the answer
/// arrives. A success listener would keep the array, and the hold, after a failure.
#[test]
fn every_task_is_heard_out() {
    let bridge = code(&kotlin("blockStore", "BlockStoreBridge"));
    assert_eq!(bridge.matches("addOnCompleteListener({ it.run() })").count(), 1);
    assert_eq!(bridge.matches(".whenEnded {").count(), 3);
    for other in ["addOnSuccessListener", "addOnFailureListener", "addOnCanceledListener", "Tasks.await"] {
        assert!(!bridge.contains(other), "{other}");
    }
    assert_eq!(bridge.matches("?.bytes").count(), 1, "`getBytes()` may give a copy each time");
}

/// Rust wipes the Java arrays it is done with before an error can leave, never the
/// one a store still reads, and copies no key into anything that is not wiped.
#[test]
fn rust_wipes_its_java_arrays_and_not_the_one_of_a_store() {
    let jni = code(&jni());
    let body = |name: &str| jni.split(name).nth(1).unwrap().split("\n    }\n").next().unwrap().to_string();
    let read = body("fn read(&self)");
    let at = |src: &str, part: &str| src.find(part).unwrap_or_else(|| panic!("{part}: {src}"));
    assert!(at(&read, "env.convert_byte_array(&record).map(Zeroizing::new);") < at(&read, "wipe_java_bytes(env, &record);"));
    assert!(at(&read, "wipe_java_bytes(env, &record);") < at(&read, "Some(bytes?)"));
    let holds = body("fn holds(&self");
    assert!(at(&holds, "wipe_java_bytes(env, &expected);") < at(&holds, "same?.i()"));
    // Block Store reads the array after the call, so it is wiped only when Kotlin never had it. That takes a Kotlin
    // side that throws nothing, whatever happens.
    let store = body("fn store(&self").split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(store.contains("if called.is_err() { wipe_java_bytes(env, &record); } called?.i()"), "{store}");
    assert_eq!(store.matches("wipe_java_bytes").count(), 1);
    let bridge = code(&kotlin("blockStore", "BlockStoreBridge")).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(bridge.contains("private inline fun safely(call: () -> Int): Int = try { call() } catch (e: Throwable) { Answer.FAILED }"));
    assert!(bridge.contains("cloud: Boolean): Int = safely { coreOrWipe(context, record).store(record, cloud) }"));
    let no_core = "try { core(context) } catch (e: Throwable) { record.fill(0) throw e }";
    assert!(bridge.contains(no_core) && bridge.matches(".fill(").count() == 1, "the core wipes everything else");
    let register = jni.split("pub fn register_block_store_bridge(").nth(1).unwrap().split("\n}\n").next().unwrap();
    assert!(register.contains("env.exception_clear();") && !register.contains("call_static_method"));
}

/// The launch only looks the class up, and only with the feature.
#[test]
fn the_launch_only_registers() {
    let ffi = source("graffito-ffi/src/lib.rs");
    let guarded = "#[cfg(feature = \"block-store\")]\n        graffito_platform::keychain::register_block_store_bridge(env);\n";
    assert!(ffi.contains(guarded) && ffi.matches("block_store").count() == 2, "nativeInit, and the hook of the instrumented test");
}

/// Off in every build: no default feature, no property that is set anywhere.
#[test]
fn the_feature_is_off() {
    for manifest in ["Cargo.toml", "graffito-platform/Cargo.toml", "graffito-ffi/Cargo.toml", "graffito-shell/Cargo.toml"] {
        let text = source(manifest);
        for line in text.lines().filter(|l| l.contains("block-store") && !l.starts_with('#')) {
            assert!(["block-store = []", "block-store = [\"graffito-platform/block-store\"]"].contains(&line), "{manifest}: {line}");
        }
    }
    assert!(!source("android/native/gradle.properties").contains("graffito.blockStore"));
    let gradle = source("android/native/app/build.gradle.kts");
    assert!(gradle.contains("providers.gradleProperty(\"graffito.blockStore\").orNull == \"true\""));
    // Google's library is named once, behind the property.
    let library = "    if (blockStore) {\n        implementation(libs.play.services.auth.blockstore)\n";
    assert!(gradle.contains(library) && gradle.matches("libs.play.services.auth.blockstore").count() == 1);
}
