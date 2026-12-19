//! Pure-Rust QR code bitmap builder for BananaOS attribution links.

use qrcode::{Color as QrColor, EcLevel, QrCode};

#[derive(Clone, Debug)]
pub struct QrMatrix {
    pub width: usize,
    pub dark: Vec<bool>,
}

impl QrMatrix {
    pub fn encode(data: &str) -> Option<Self> {
        let code = QrCode::with_error_correction_level(data.as_bytes(), EcLevel::M).ok()?;
        let width = code.width();
        let mut dark = Vec::with_capacity(width * width);
        for y in 0..width {
            for x in 0..width {
                dark.push(code[(x, y)] == QrColor::Dark);
            }
        }
        Some(Self { width, dark })
    }

    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        self.dark.get(y * self.width + x).copied().unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_bananaos_website() {
        let qr = QrMatrix::encode("https://bananaos-cfw.dev").expect("qr");
        assert!(qr.width >= 21);
        assert_eq!(qr.dark.len(), qr.width * qr.width);
        // Top-left finder pattern corner is always dark.
        assert!(qr.is_dark(0, 0));
    }
}
