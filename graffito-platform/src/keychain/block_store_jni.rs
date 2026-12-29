//! The calls to `com.byteapps.graffito.platform.BlockStoreBridge`, the Kotlin
//! object that talks to Google Block Store. Kotlin has to do it: `FindClass` on a
//! Rust worker thread does not see the app's classes, and the calls answer through
//! `Task`s. Nothing is decided here or there beyond what a call needs; see
//! [`super::block_store`].
//!
//! Key text crosses as a Java byte array only. Going out, Kotlin wipes the array
//! once Block Store has answered: it reads the array after the call has returned,
//! so a wipe here would store zeros. Only when the call fails before Kotlin has the
//! array, it is wiped here. Coming in ([`BlockStoreCalls::read`]) it is
//! wiped here, right after the copy.

use std::sync::OnceLock;

use jni::objects::{Global, JClass, JObject, JValue, JValueOwned};
use jni::signature::MethodSignature;
use jni::strings::JNIStr;
use jni::{jni_sig, jni_str, Env};
use zeroize::Zeroizing;

use super::android::{as_byte_array, attached, wipe_java_bytes};
use super::backup_record::{BackupId, Peek};
use super::backup_state::LateStore;
use super::block_store::{BlockStoreCalls, CallError};

static BRIDGE: OnceLock<Global<JClass<'static>>> = OnceLock::new();

/// Look the Kotlin object up, once, on a thread that a Java frame of the app is on
/// (`nativeInit`). It only finds the class: nothing of it runs, and Block Store is
/// not touched. An app built without it (the Gradle property is off) leaves the
/// backup without Play services, never a pending exception.
pub fn register_block_store_bridge(env: &mut Env) {
    if BRIDGE.get().is_some() {
        return;
    }
    let found = env
        .find_class(jni_str!("com/byteapps/graffito/platform/BlockStoreBridge"))
        .and_then(|class| env.new_global_ref(class));
    match found {
        Ok(class) => {
            let _ = BRIDGE.set(class);
        }
        Err(_) => {
            env.exception_clear();
            eprintln!("cb: cloud-backup bridge=missing");
        }
    }
}

/// Answers of the Kotlin side: from zero up a result, below it one of these, or
/// `-1000 - <status code>`. The same numbers are in `BlockStoreCore.kt`.
fn error_of(answer: i32) -> CallError {
    match answer {
        -1 => CallError::TimedOut,
        -2 => CallError::Held,
        -3 => CallError::NoPlayServices,
        -6 => CallError::Suspended,
        -7 => CallError::NotSupported,
        code if code <= -1000 => CallError::Failed(Some(-1000 - code)),
        _ => CallError::Failed(None), // -4: on the main thread; -5: no status code
    }
}

fn answer(value: i32) -> Result<i32, CallError> {
    if value < 0 { Err(error_of(value)) } else { Ok(value) }
}

/// One static method of the bridge, with the application context as its first
/// argument. An exception is cleared and says no more than "failed".
fn bridge<T>(
    f: impl FnOnce(&mut Env, &JClass, &JObject) -> jni::errors::Result<T>,
) -> Result<T, CallError> {
    let class = BRIDGE.get().ok_or(CallError::NoPlayServices)?;
    attached(|env| {
        let context = ndk_context::android_context().context().cast();
        let done = unsafe { env.as_cast_raw::<JObject>(&context) }.and_then(|context| f(env, class, &context));
        done.map_err(|_| {
            env.exception_clear();
            CallError::Failed(None)
        })
    })
    .map_err(|_| CallError::Failed(None))?
}

fn call<'e, 's, 'a>(
    env: &mut Env<'e>,
    class: &JClass,
    name: &JNIStr,
    sig: impl AsRef<MethodSignature<'s, 'a>>,
    args: &[JValue],
) -> jni::errors::Result<JValueOwned<'e>> {
    env.call_static_method(class, name, sig, args)
}

fn number(name: &JNIStr) -> Result<i32, CallError> {
    answer(bridge(|env, class, context| {
        call(env, class, name, jni_sig!("(Landroid/content/Context;)I"), &[JValue::Object(context)])?.i()
    })?)
}

pub(super) struct JniCalls;

impl BlockStoreCalls for JniCalls {
    fn screen_lock(&self) -> Result<bool, CallError> {
        Ok(number(jni_str!("screenLock"))? == 1)
    }

    fn end_to_end(&self) -> Result<bool, CallError> {
        Ok(number(jni_str!("endToEnd"))? == 1)
    }

    fn peek(&self) -> Result<Peek, CallError> {
        let (kind, id) = bridge(|env, class, context| {
            let out = env.byte_array_from_slice(&[0; 16])?;
            let args = [JValue::Object(context), JValue::Object(&out)];
            let kind = call(env, class, jni_str!("peek"), jni_sig!("(Landroid/content/Context;[B)I"), &args)?.i()?;
            Ok((kind, env.convert_byte_array(&out)?))
        })?;
        let id = BackupId::from_raw(id.try_into().map_err(|_| CallError::Failed(None))?);
        match answer(kind)? {
            0 => Ok(Peek::None),
            1 => Ok(Peek::Key(id)),
            2 => Ok(Peek::Cleared),
            3 => Ok(Peek::Damaged(id)),
            4 => Ok(Peek::Foreign(id)),
            _ => Err(CallError::Failed(None)),
        }
    }

    fn holds(&self, expected: Zeroizing<Vec<u8>>) -> Result<bool, CallError> {
        let same = bridge(|env, class, context| {
            let expected = env.byte_array_from_slice(&expected)?;
            let args = [JValue::Object(context), JValue::Object(&expected)];
            let same = call(env, class, jni_str!("holds"), jni_sig!("(Landroid/content/Context;[B)I"), &args);
            wipe_java_bytes(env, &expected);
            same?.i()
        })?;
        Ok(answer(same)? == 1)
    }

    fn read(&self) -> Result<Option<Zeroizing<Vec<u8>>>, CallError> {
        let (found, record) = bridge(|env, class, context| {
            let found = env.new_int_array(1)?;
            let args = [JValue::Object(context), JValue::Object(&found)];
            let record = call(env, class, jni_str!("read"), jni_sig!("(Landroid/content/Context;[I)[B"), &args)?.l()?;
            let bytes = if record.is_null() {
                None
            } else {
                let record = as_byte_array(env, record);
                let bytes = env.convert_byte_array(&record).map(Zeroizing::new);
                wipe_java_bytes(env, &record);
                Some(bytes?)
            };
            let mut answer = [0];
            found.get_region(env, 0, &mut answer)?;
            Ok((answer[0], bytes))
        })?;
        answer(found)?;
        Ok(record)
    }

    fn store(&self, record: Zeroizing<Vec<u8>>, cloud: bool) -> Result<(), CallError> {
        let stored = bridge(|env, class, context| {
            let record = env.byte_array_from_slice(&record)?;
            let args = [JValue::Object(context), JValue::Object(&record), JValue::Bool(cloud)];
            let called = call(env, class, jni_str!("store"), jni_sig!("(Landroid/content/Context;[BZ)I"), &args);
            // `store` throws nothing, so a call that failed never got to Kotlin.
            if called.is_err() {
                wipe_java_bytes(env, &record);
            }
            called?.i()
        })?;
        answer(stored).map(drop)
    }

    fn late_store(&self) -> LateStore {
        match number(jni_str!("lateStore")) {
            Ok(0) | Err(CallError::NoPlayServices) => LateStore::None,
            Ok(2) => LateStore::Ended { well: true },
            Ok(3) => LateStore::Ended { well: false },
            // 1, and no answer at all: then nothing is sent.
            _ => LateStore::Pending,
        }
    }

    fn nudge(&self) {
        let _ = bridge(|env, class, context| {
            call(env, class, jni_str!("nudge"), jni_sig!("(Landroid/content/Context;)V"), &[JValue::Object(context)])?.v()
        });
    }
}

/// Test hooks only: every call of [`JniCalls`] once, on a real Block Store, for the
/// instrumented `BlockStoreBridgeTest`; the names of the steps that went wrong. It
/// starts and ends with a tombstone, and does nothing when the entry holds more.
#[cfg(feature = "ui-test-hooks")]
pub fn test_block_store_calls(material: &str) -> String {
    use super::backup_record::{backup_id, key_record, tombstone};
    if !matches!(JniCalls.peek(), Ok(Peek::None | Peek::Cleared)) {
        return "the entry is in use".into();
    }
    let Some((_, record)) = key_record(material) else { return "the text".into() };
    let id = backup_id(material);
    let steps = [
        ("screen_lock", JniCalls.screen_lock().is_ok()),
        ("end_to_end", JniCalls.end_to_end().is_ok()),
        ("store", JniCalls.store(record.clone(), false) == Ok(())),
        ("late_store", JniCalls.late_store() == LateStore::None),
        ("peek", JniCalls.peek() == Ok(Peek::Key(id))),
        ("holds", JniCalls.holds(record.clone()) == Ok(true)),
        ("holds other", JniCalls.holds(tombstone()) == Ok(false)),
        ("read", matches!(JniCalls.read(), Ok(Some(r)) if *r == *record)),
        ("clear", JniCalls.store(tombstone(), false) == Ok(())),
        ("cleared", JniCalls.peek() == Ok(Peek::Cleared)),
    ];
    let bad: Vec<&str> = steps.iter().filter(|s| !s.1).map(|s| s.0).collect();
    bad.join(", ")
}
