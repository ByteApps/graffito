//! QR codes are drawn module for module as qrcode 0.14.1 drew them
//! (`fixtures/qr-matrices.txt`), so a library update changes no code a signer
//! or a phone has to read.

use graffito_shell::{qr_matrix, secret_qr_matrix};

#[test]
fn the_modules_are_the_old_ones() {
    let mut cases = 0;
    let text = include_str!("fixtures/qr-matrices.txt");
    for case in text.split("\n>").skip(1) {
        let (head, rows) = case.split_once('\n').unwrap();
        let (name, data) = head.split_once(' ').unwrap();
        let want: Vec<bool> = rows
            .bytes()
            .filter(|b| *b != b'\n')
            .map(|b| b == b'#')
            .collect();
        let got = qr_matrix(data);
        assert_eq!(
            got.width() as usize,
            rows.lines().next().unwrap().len(),
            "{name}"
        );
        assert!(got.modules() == want, "{name}: other modules");
        assert!(
            secret_qr_matrix(data).modules() == want,
            "{name}: other modules (secret)"
        );
        cases += 1;
    }
    assert_eq!(cases, 4);
}
