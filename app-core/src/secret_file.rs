//! Crash-safe storage helpers for the Android SecretStore backend
//! (`src/keychain/android.rs`), kept here so they build and test on any
//! host: the app crate itself only builds for Apple and Android targets.
//!
//! The Android backend keeps each account's wrapped secret as one file,
//! `iv_len(1) || iv || ciphertext+tag`. Two rules:
//! - [`write_atomic`]: a store never overwrites that file in place. It
//!   writes and fsyncs a sibling temp file, then renames it over the old
//!   one, so a write cut off by a crash or power loss leaves the previous
//!   file intact instead of a truncated one.
//! - [`split_wrapped_blob`]: a damaged file is an error, never a panic, so
//!   one bad file can't crash the app on every launch.

use std::io::Write as _;
use std::path::{Path, PathBuf};

/// AES-GCM tag length; a blob with less ciphertext than this can't be valid.
const GCM_TAG_LEN: usize = 16;

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name)
}

/// Replace `path` with `bytes` atomically (temp file + fsync + rename +
/// best-effort fsync of the directory). On error the old file, if any, is
/// untouched.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = temp_path(path);
    let result = (|| {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)?;
        if let Some(dir) = path.parent() {
            if let Ok(d) = std::fs::File::open(dir) {
                let _ = d.sync_all();
            }
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Split a stored blob into `(iv, ciphertext+tag)`, rejecting anything
/// too short to be one instead of panicking on an out-of-range slice.
pub fn split_wrapped_blob(blob: &[u8]) -> Result<(&[u8], &[u8]), String> {
    let (&iv_len, rest) = blob.split_first().ok_or("stored key file is empty")?;
    let iv_len = iv_len as usize;
    if iv_len == 0 || rest.len() < iv_len + GCM_TAG_LEN {
        return Err(format!("stored key file is damaged ({} bytes)", blob.len()));
    }
    Ok(rest.split_at(iv_len))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("graffito-secret-file-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn split_accepts_a_well_formed_blob() {
        let mut blob = vec![12u8];
        blob.extend_from_slice(&[1u8; 12]);
        blob.extend_from_slice(&[2u8; 40]);
        let (iv, ct) = split_wrapped_blob(&blob).unwrap();
        assert_eq!(iv, &[1u8; 12]);
        assert_eq!(ct, &[2u8; 40][..]);
    }

    #[test]
    fn split_rejects_damaged_blobs_without_panicking() {
        assert!(split_wrapped_blob(&[]).is_err());
        assert!(split_wrapped_blob(&[12]).is_err());
        assert!(split_wrapped_blob(&[12, 1, 2, 3]).is_err()); // cut off inside the IV
        let mut cut_in_tag = vec![12u8];
        cut_in_tag.extend_from_slice(&[0u8; 12 + 5]);
        assert!(split_wrapped_blob(&cut_in_tag).is_err());
        assert!(split_wrapped_blob(&[0, 9, 9, 9]).is_err()); // zero-length IV
        assert!(split_wrapped_blob(&[255; 10]).is_err());
    }

    #[test]
    fn write_atomic_creates_and_replaces() {
        let dir = scratch_dir("replace");
        let path = dir.join("kc-main.bin");
        write_atomic(&path, b"first").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        write_atomic(&path, b"second, longer").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second, longer");
        assert!(!temp_path(&path).exists(), "no temp file left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn interrupted_write_leaves_the_old_file_intact() {
        let dir = scratch_dir("interrupted");
        let path = dir.join("kc-main.bin");
        write_atomic(&path, b"the good copy").unwrap();
        // A write that died before its rename leaves only a partial temp file.
        std::fs::write(temp_path(&path), b"the go").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"the good copy");
        // The next store still succeeds and replaces the stale temp file.
        write_atomic(&path, b"newer copy").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"newer copy");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn written_file_is_private_to_the_app() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch_dir("mode");
        let path = dir.join("kc-main.bin");
        write_atomic(&path, b"x").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
