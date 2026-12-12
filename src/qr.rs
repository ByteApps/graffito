//! QR out: shell `QrMatrix` → slint Image (address QR, SeedQR reveal, …).
//!
//! The encoding half (data → modules) lives in `graffito-shell`
//! (`qr_matrix`); this file only paints a matrix.

use graffito_shell::QrMatrix;

pub use graffito_shell::{qr_matrix, secret_qr_matrix};

/// Paint a matrix: 2 embedded quiet modules, not the spec's 4: every QR in
/// this UI sits on a white card whose padding supplies the rest — 4 embedded
/// modules doubled up with the card and read as a wall of white (user
/// feedback). An empty matrix is the default (empty) image.
pub fn matrix_to_image(m: &QrMatrix) -> slint::Image {
    if m.is_empty() {
        return slint::Image::default();
    }
    let width = m.width() as usize;
    let quiet = 2usize;
    let side = width + quiet * 2;
    let mut buf = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(side as u32, side as u32);
    let px = buf.make_mut_slice();
    for p in px.iter_mut() {
        *p = slint::Rgb8Pixel { r: 255, g: 255, b: 255 };
    }
    let modules = m.modules();
    for y in 0..width {
        for x in 0..width {
            if modules[y * width + x] {
                px[(y + quiet) * side + (x + quiet)] = slint::Rgb8Pixel { r: 0, g: 0, b: 0 };
            }
        }
    }
    slint::Image::from_rgb8(buf)
}

/// String → Image (test helper; the app paths hold matrices).
#[cfg(test)]
pub fn qr_image(data: &str) -> Option<slint::Image> {
    let m = qr_matrix(data);
    if m.is_empty() {
        None
    } else {
        Some(matrix_to_image(&m))
    }
}

/// The pre-extraction implementation, kept only so a test can prove the
/// matrix path paints exactly the same pixels.
#[cfg(test)]
pub fn qr_image_legacy(data: &str) -> Option<slint::Image> {
    let code = qrcode::QrCode::new(data.as_bytes()).ok()?;
    let width = code.width();
    let colors = code.to_colors();
    let quiet = 2usize;
    let side = width + quiet * 2;
    let mut buf = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(side as u32, side as u32);
    let px = buf.make_mut_slice();
    for p in px.iter_mut() {
        *p = slint::Rgb8Pixel { r: 255, g: 255, b: 255 };
    }
    for y in 0..width {
        for x in 0..width {
            if colors[y * width + x] == qrcode::Color::Dark {
                px[(y + quiet) * side + (x + quiet)] = slint::Rgb8Pixel { r: 0, g: 0, b: 0 };
            }
        }
    }
    Some(slint::Image::from_rgb8(buf))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(i: &slint::Image) -> (u32, u32, Vec<u8>) {
        let b = i.to_rgb8().expect("rgb8 image");
        (b.width(), b.height(), b.as_bytes().to_vec())
    }

    #[test]
    fn matrix_image_equals_legacy_pixels() {
        let long_descriptor = format!("tr([deadbeef/86h/0h/0h]xpub{}/<0;1>/*)", "A1b2C3".repeat(20));
        let words = "abandon ".repeat(23) + "art";
        let binaryish = "\u{1}\u{2}\u{ff}\u{7f}~`!@#$%^&*()_+{}|:<>?\u{e9}\u{1F600}";
        let inputs = [
            "BC1PQ0000000000000000000000000000000000000000000000000000000".to_string(),
            "UR:CRYPTO-PSBT/1-1/HKADCSJNCPFGAXHDMOCKPREVIEWFRAME".to_string(),
            long_descriptor,
            words,
            binaryish.to_string(),
            "x".repeat(1200),
        ];
        for data in inputs {
            let old = qr_image_legacy(&data).expect("legacy encodes");
            let new = matrix_to_image(&qr_matrix(&data));
            assert_eq!(pixels(&old), pixels(&new), "pixels differ for {} bytes", data.len());
        }
    }

    #[test]
    fn unencodable_and_empty_are_the_empty_image() {
        let too_long = "x".repeat(4000);
        assert!(qr_image_legacy(&too_long).is_none());
        assert!(qr_image(&too_long).is_none());
        assert_eq!(matrix_to_image(&qr_matrix(&too_long)).size().width, 0);
        assert_eq!(matrix_to_image(&QrMatrix::default()).size().width, 0);
    }
}
