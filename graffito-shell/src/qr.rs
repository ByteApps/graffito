//! QR codes as data: a square matrix of dark/light modules, no pixels and no
//! toolkit. A front end turns a matrix into whatever image type it draws.
//!
//! An empty matrix (`width == 0`) means "no image".
//!
//! [`SecretQrMatrix`] is the same thing for QR codes of secret material
//! (private-key QR, SeedQR, ML-KEM private key): its own copy of the modules
//! is zeroized on drop, and `Debug` prints only the size. Copies made by the
//! encoder or by a front end's image are outside its reach.

use zeroize::Zeroize;

/// Square QR module matrix, row-major, `true` = dark. No quiet zone.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct QrMatrix {
    width: u32,
    modules: Vec<bool>,
}

/// Compact `Debug`: the size and a FNV-1a hash of the modules, not one line
/// per module, so snapshots of views stay readable and still change when any
/// module does.
impl std::fmt::Debug for QrMatrix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for m in &self.modules {
            h = (h ^ (*m as u64)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        write!(f, "QrMatrix({0}x{0}, fnv1a {h:016x})", self.width)
    }
}

impl QrMatrix {
    /// `modules.len()` must equal `width * width`; otherwise the matrix is empty.
    pub fn new(width: u32, modules: Vec<bool>) -> Self {
        if (width as usize) * (width as usize) != modules.len() {
            return Self::default();
        }
        Self { width, modules }
    }
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn modules(&self) -> &[bool] {
        &self.modules
    }
    pub fn is_empty(&self) -> bool {
        self.width == 0
    }
    /// Dark module at column `x`, row `y`.
    pub fn is_dark(&self, x: u32, y: u32) -> bool {
        x < self.width && y < self.width && self.modules[(y * self.width + x) as usize]
    }
}

/// Encode `data` (as bytes, auto version, default error correction) into a
/// matrix; empty when the data does not fit any QR version.
pub fn qr_matrix(data: &str) -> QrMatrix {
    let Ok(code) = qrcode::QrCode::new(data.as_bytes()) else {
        return QrMatrix::default();
    };
    let width = code.width() as u32;
    let modules = code
        .to_colors()
        .into_iter()
        .map(|c| c == qrcode::Color::Dark)
        .collect();
    QrMatrix::new(width, modules)
}

/// [`QrMatrix`] for secret material: wiped on drop, redacted `Debug`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SecretQrMatrix(QrMatrix);

impl SecretQrMatrix {
    pub fn new(width: u32, modules: Vec<bool>) -> Self {
        Self(QrMatrix::new(width, modules))
    }
    pub fn width(&self) -> u32 {
        self.0.width
    }
    pub fn modules(&self) -> &[bool] {
        &self.0.modules
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn is_dark(&self, x: u32, y: u32) -> bool {
        self.0.is_dark(x, y)
    }
    /// Borrow as a plain matrix (e.g. to hand to an image adapter). The
    /// borrow does not copy the modules.
    pub fn as_matrix(&self) -> &QrMatrix {
        &self.0
    }
}

/// Like [`qr_matrix`], for secret data. The intermediate colour buffer is
/// wiped here; the `qrcode` encoder's own internal buffers cannot be reached
/// and are freed unwiped, as is any pixel copy a front end makes.
pub fn secret_qr_matrix(data: &str) -> SecretQrMatrix {
    let Ok(code) = qrcode::QrCode::new(data.as_bytes()) else {
        return SecretQrMatrix::default();
    };
    let width = code.width() as u32;
    let mut colors: Vec<bool> = code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect();
    let m = SecretQrMatrix(QrMatrix::new(width, colors.clone()));
    colors.zeroize();
    m
}

impl Drop for SecretQrMatrix {
    fn drop(&mut self) {
        self.0.modules.zeroize();
        self.0.width = 0;
    }
}

impl std::fmt::Debug for SecretQrMatrix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<redacted qr, {}x{}>", self.0.width, self.0.width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_is_square() {
        let m = qr_matrix("bc1ptest");
        assert!(!m.is_empty());
        assert_eq!(m.modules().len(), (m.width() * m.width()) as usize);
        // finder pattern: top-left module is dark
        assert!(m.is_dark(0, 0));
        assert!(!m.is_dark(m.width(), 0));
    }

    #[test]
    fn too_long_is_empty() {
        assert!(qr_matrix(&"x".repeat(4000)).is_empty());
    }

    #[test]
    fn bad_shape_is_empty() {
        assert!(QrMatrix::new(3, vec![true; 8]).is_empty());
    }

    #[test]
    fn secret_debug_redacts_and_equals() {
        let s = secret_qr_matrix("abandon ability");
        let d = format!("{s:?}");
        assert!(d.starts_with("<redacted qr"));
        assert!(!d.contains("true") && !d.contains("false"));
        assert_eq!(s, s.clone());
        assert_ne!(s, SecretQrMatrix::default());
    }
}
