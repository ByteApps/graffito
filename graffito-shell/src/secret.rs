//! Wipe-on-drop wrappers for view fields that hold secrets (recovery phrase,
//! armored private key). A plain `String` frees its buffer unwiped; these
//! zero it first, and never print their contents.
//!
//! Scope: this covers the Rust-side copies in the view structs only. A front
//! end that mirrors the value into its toolkit (e.g. a Slint `SharedString`)
//! holds its own copy, which these types cannot wipe.

use zeroize::Zeroizing;

/// A secret string, zeroized on drop. `Debug` prints only the length.
#[derive(Clone, Default, PartialEq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<redacted, {} bytes>", self.0.len())
    }
}

impl From<String> for Secret {
    fn from(s: String) -> Self {
        Secret(Zeroizing::new(s))
    }
}

/// Moves an already wipe-on-drop buffer in, without a copy.
impl From<Zeroizing<String>> for Secret {
    fn from(s: Zeroizing<String>) -> Self {
        Secret(s)
    }
}

impl From<&str> for Secret {
    fn from(s: &str) -> Self {
        Secret(Zeroizing::new(s.to_string()))
    }
}

/// A list of secret strings; every element is zeroized on drop.
#[derive(Clone, Default, PartialEq)]
pub struct SecretList(Vec<Secret>);

impl SecretList {
    pub fn iter(&self) -> impl Iterator<Item = &Secret> {
        self.0.iter()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for SecretList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<redacted, {} items>", self.0.len())
    }
}

impl From<Vec<String>> for SecretList {
    fn from(v: Vec<String>) -> Self {
        SecretList(v.into_iter().map(Secret::from).collect())
    }
}

impl FromIterator<String> for SecretList {
    fn from_iter<I: IntoIterator<Item = String>>(it: I) -> Self {
        SecretList(it.into_iter().map(Secret::from).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_redacts() {
        let s = Secret::from("abandon ability");
        assert_eq!(format!("{s:?}"), "<redacted, 15 bytes>");
        let l: SecretList = vec!["a".to_string(), "b".to_string()].into();
        assert_eq!(format!("{l:?}"), "<redacted, 2 items>");
        assert!(!format!("{:?}", (s.clone(), l.clone())).contains("abandon"));
    }

    #[test]
    fn eq_clone_default() {
        let a = Secret::from("x".to_string());
        assert_eq!(a, a.clone());
        assert_ne!(a, Secret::default());
        assert_eq!(a.as_str(), "x");
        let l: SecretList = ["p", "q"].iter().map(|s| s.to_string()).collect();
        assert_eq!(l, l.clone());
        assert_eq!(l.iter().map(|s| s.as_str()).collect::<Vec<_>>(), ["p", "q"]);
    }
}
