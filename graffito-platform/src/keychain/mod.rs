//! SecretStore backend (PLAN "Key storage"), dispatched by platform:
//! - Apple (macOS + iOS): Keychain + LAContext — `apple`.
//! - Android: AES-GCM key in the hardware-backed AndroidKeyStore wrapping
//!   the material blob at rest — `android`.
//!
//! Both expose the same surface: `store_secret_protected`, `is_synced`,
//! `load_secret_protected`, `reveal_secret`, `delete_secret`, plus the
//! `--spike` helpers (`spike`, `spike_auth`).
//!
//! Apple additionally carries the crash-safe two-phase write — a store
//! never destroys the live item before a verified copy exists under a
//! staging account, and a load adopts a staging copy left by an
//! interrupted write (`spike_atomic`, `spike_atomic_auth`). Android's
//! backend writes one encrypted blob file, through
//! `app_core::secret_file::write_atomic` (temp file + rename), so an
//! interrupted store leaves the previous file intact.

// Platform-independent: the "key lost" decision table and its sentinel
// (Android uses it; the shell matches the sentinel on every platform).
mod outcome;
pub use outcome::*;

#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(target_vendor = "apple")]
pub use apple::*;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub use android::*;
