//! BananaOS pixel-art palettes and accent system.
//!
//! Colour values and WCAG contrast ink calculation are adapted from BananaLinux's
//! MIT-licensed `ui/rnds/RndsUI.cpp` (Copyright (c) 2026 JorreFog and the Banana contributors).

use raylib_sys as rl;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn hex(v: u32) -> Self {
        Self {
            r: ((v >> 16) & 0xff) as u8,
            g: ((v >> 8) & 0xff) as u8,
            b: (v & 0xff) as u8,
            a: 255,
        }
    }

    pub fn from_hex_str(s: &str) -> Option<Self> {
        let hex = s.trim().strip_prefix('#')?;
        if hex.len() != 6 {
            return None;
        }
        let n = u32::from_str_radix(hex, 16).ok()?;
        Some(Self::hex(n))
    }

    pub fn with_alpha(self, alpha: f32) -> Self {
        Self {
            a: (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
            ..self
        }
    }

    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let lerp = |a: u8, b: u8| -> u8 { ((a as f32) * (1.0 - t) + (b as f32) * t).round() as u8 };
        Self {
            r: lerp(self.r, other.r),
            g: lerp(self.g, other.g),
            b: lerp(self.b, other.b),
            a: lerp(self.a, other.a),
        }
    }

    pub const fn to_rl(self) -> rl::Color {
        rl::Color {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }

    fn rel_lum(self) -> f32 {
        let ch = |v: u8| {
            let x = v as f32 / 255.0;
            if x <= 0.03928 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(self.r) + 0.7152 * ch(self.g) + 0.0722 * ch(self.b)
    }

    pub fn contrast_ratio(self, other: Self) -> f32 {
        let la = self.rel_lum();
        let lb = other.rel_lum();
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AccentId {
    #[default]
    Yellow,
    Orange,
    Blue,
    Red,
    Green,
    Purple,
    Pink,
}

impl AccentId {
    pub const ALL: [Self; 7] = [
        Self::Yellow,
        Self::Orange,
        Self::Blue,
        Self::Red,
        Self::Green,
        Self::Purple,
        Self::Pink,
    ];

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&a| a == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|&a| a == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    pub fn palette(self) -> AccentPalette {
        match self {
            Self::Yellow => {
                AccentPalette::from_hex(0xf0b429, 0xffe68a, 0x8a5a00, 0xffcf5c, 0xc98f12)
            }
            Self::Orange => {
                AccentPalette::from_hex(0xf0832c, 0xffd0a6, 0x7a360a, 0xf5a462, 0xc96616)
            }
            Self::Blue => AccentPalette::from_hex(0x4a9fe0, 0xb7e1ff, 0x0f3f66, 0x7cc0f2, 0x2f7fc0),
            Self::Red => AccentPalette::from_hex(0xe8574d, 0xffb8b0, 0x7a1a14, 0xf58a80, 0xc23b32),
            Self::Green => {
                AccentPalette::from_hex(0x56bf6b, 0xbff0c8, 0x1d5a2b, 0x86d896, 0x3d9a52)
            }
            Self::Purple => {
                AccentPalette::from_hex(0xa07ae6, 0xddd0ff, 0x43266e, 0xbfa4f2, 0x7f58c4)
            }
            Self::Pink => AccentPalette::from_hex(0xec6fa8, 0xffc6e0, 0x7a1f4a, 0xf59cc4, 0xc9508a),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AccentPalette {
    pub base: Rgba,
    pub light: Rgba,
    pub dark: Rgba,
    pub band: Rgba,
    pub low: Rgba,
}

impl AccentPalette {
    const fn from_hex(base: u32, light: u32, dark: u32, band: u32, low: u32) -> Self {
        Self {
            base: Rgba::hex(base),
            light: Rgba::hex(light),
            dark: Rgba::hex(dark),
            band: Rgba::hex(band),
            low: Rgba::hex(low),
        }
    }
}

/// High-contrast foreground ink (`#17161c` or `#ffffff`) for a given background surface.
pub fn ink_on(bg: Rgba) -> Rgba {
    const DARK: Rgba = Rgba::hex(0x17161c);
    const LIGHT: Rgba = Rgba::hex(0xffffff);
    if bg.contrast_ratio(DARK) >= bg.contrast_ratio(LIGHT) {
        DARK
    } else {
        LIGHT
    }
}

/// Secondary ink on a tinted surface that stays at or above 4.5:1 contrast.
pub fn sub_ink_on(bg: Rgba) -> Rgba {
    let ink = ink_on(bg);
    for step in 10..=20 {
        let t = step as f32 / 20.0;
        let candidate = bg.mix(ink, t);
        if candidate.contrast_ratio(bg) >= 4.5 {
            return candidate;
        }
    }
    ink
}

/// Complete BananaOS dark / light palette matching `RndsUI.cpp`.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub is_dark: bool,
    pub accent: AccentPalette,
    pub ink: Rgba,
    pub muted: Rgba,
    pub line: Rgba,
    pub edge: Rgba,
    pub red: Rgba,
    pub green: Rgba,
    pub shade: Rgba,
    pub screen_bg: Rgba,
    pub screen_frame: Rgba,
    pub dither_a: Rgba,
    pub dither_b: Rgba,
    pub sheet_base: Rgba,
    pub sheet_mix: f32,
    pub sheet_hi: Rgba,
    pub sheet_lo: Rgba,
    pub panel_band: Rgba,
    pub panel_body: Rgba,
    pub panel_low: Rgba,
    pub chip_band: Rgba,
    pub chip_body: Rgba,
    pub frame_border: Rgba,
    pub frame_bg: Rgba,
    pub meter_bg: Rgba,
    pub brand_bg: Rgba,
    pub kbd_bg: Rgba,
    pub kbd_ink: Rgba,
    pub rule: Rgba,
    pub bubble_band: Rgba,
    pub bubble_body: Rgba,
    pub bubble_low: Rgba,
    pub track_bg: Rgba,
    pub track_hi: Rgba,
    pub rail_bg: Rgba,
    pub fav_border: Rgba,
    pub fav_band: Rgba,
    pub fav_body: Rgba,
    pub fav_ink: Rgba,
    pub floor: Rgba,
    pub modal_scrim: Rgba,
}

impl Palette {
    pub fn build(mode: ThemeMode, accent_id: AccentId) -> Self {
        let accent = accent_id.palette();
        match mode {
            ThemeMode::Dark => Self {
                is_dark: true,
                accent,
                ink: Rgba::hex(0xf1ede2),
                muted: Rgba::hex(0xa39d8e),
                line: Rgba::hex(0x8a8374),
                edge: Rgba::hex(0xe8e2d3),
                red: Rgba::hex(0xff3b4a),
                green: Rgba::hex(0x56bf6b),
                shade: Rgba::new(0, 0, 0, 110),
                screen_bg: Rgba::hex(0x17161c),
                screen_frame: Rgba::hex(0x0b0a0d),
                dither_a: Rgba::new(255, 255, 255, 24),
                dither_b: Rgba::new(255, 255, 255, 11),
                sheet_base: Rgba::hex(0x15141a),
                sheet_mix: 0.34,
                sheet_hi: Rgba::new(255, 255, 255, 26),
                sheet_lo: Rgba::new(0, 0, 0, 90),
                panel_band: Rgba::hex(0x3a3540),
                panel_body: Rgba::hex(0x17161c),
                panel_low: Rgba::hex(0x0b0a0d),
                chip_band: Rgba::hex(0x2e2b33),
                chip_body: Rgba::hex(0x121117),
                frame_border: Rgba::hex(0xe8e2d3),
                frame_bg: Rgba::hex(0x17161c),
                meter_bg: Rgba::hex(0x15141a),
                brand_bg: Rgba::hex(0x262219),
                kbd_bg: Rgba::hex(0xf1ede2),
                kbd_ink: Rgba::hex(0x17161c),
                rule: Rgba::hex(0x45403d),
                bubble_band: Rgba::hex(0x38333b),
                bubble_body: Rgba::hex(0x191820),
                bubble_low: Rgba::hex(0x0f0e13),
                track_bg: Rgba::hex(0x100f14),
                track_hi: Rgba::hex(0x353039),
                rail_bg: Rgba::hex(0x100f14),
                fav_border: Rgba::hex(0xff3b4a),
                fav_band: Rgba::hex(0x5a2430),
                fav_body: Rgba::hex(0x2a1016),
                fav_ink: Rgba::hex(0xff8a96),
                floor: Rgba::new(0, 0, 0, 90),
                modal_scrim: Rgba::new(8, 8, 12, 185),
            },
            ThemeMode::Light => {
                let sh = Rgba::hex(0x3a2e14);
                Self {
                    is_dark: false,
                    accent,
                    ink: Rgba::hex(0x2a2620),
                    muted: Rgba::hex(0x7a7262),
                    line: Rgba::hex(0xa69d8c),
                    edge: Rgba::hex(0x3a342c),
                    red: Rgba::hex(0xe23b4a),
                    green: Rgba::hex(0x2d8a42),
                    shade: sh.with_alpha(0.22),
                    screen_bg: Rgba::hex(0xf3efe6),
                    screen_frame: Rgba::hex(0xd4ccbd),
                    dither_a: sh.with_alpha(0.075),
                    dither_b: sh.with_alpha(0.035),
                    sheet_base: Rgba::hex(0xfdfbf6),
                    sheet_mix: 0.28,
                    sheet_hi: Rgba::new(255, 255, 255, 145),
                    sheet_lo: sh.with_alpha(0.12),
                    panel_band: Rgba::hex(0xffffff),
                    panel_body: Rgba::hex(0xf6f2ea),
                    panel_low: Rgba::hex(0xd8d0c0),
                    chip_band: Rgba::hex(0xffffff),
                    chip_body: Rgba::hex(0xf6f2ea),
                    frame_border: Rgba::hex(0x3a342c),
                    frame_bg: Rgba::hex(0xebe5d9),
                    meter_bg: Rgba::hex(0xe3dccd),
                    brand_bg: Rgba::hex(0x262219),
                    kbd_bg: Rgba::hex(0x3a342c),
                    kbd_ink: Rgba::hex(0xf2f6fa),
                    rule: Rgba::hex(0xd6cfc0),
                    bubble_band: Rgba::hex(0xffffff),
                    bubble_body: Rgba::hex(0xfaf7f0),
                    bubble_low: Rgba::hex(0xddd5c6),
                    track_bg: Rgba::hex(0xe6dfd0),
                    track_hi: Rgba::hex(0xffffff),
                    rail_bg: Rgba::hex(0xe6dfd0),
                    fav_border: Rgba::hex(0xe23b4a),
                    fav_band: Rgba::hex(0xfff2f3),
                    fav_body: Rgba::hex(0xffdfe3),
                    fav_ink: Rgba::hex(0xc8283a),
                    floor: sh.with_alpha(0.20),
                    modal_scrim: Rgba::new(26, 22, 16, 150),
                }
            }
        }
    }

    pub fn sheet_fill(&self, tint: Rgba) -> Rgba {
        self.sheet_base.mix(tint, self.sheet_mix)
    }

    /// Accent color adjusted for crisp text legibility on dark vs warm-light panels.
    pub fn accent_text(&self) -> Rgba {
        if self.is_dark {
            self.accent.base
        } else {
            self.accent.dark
        }
    }
}

/// BananaOS cubic-bezier easing curve used for focus slot glides.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banana_yellow_uses_dark_ink() {
        let yellow = AccentId::Yellow.palette().base;
        assert_eq!(ink_on(yellow), Rgba::hex(0x17161c));
        assert!(sub_ink_on(yellow).contrast_ratio(yellow) >= 4.5);
    }

    #[test]
    fn parses_hex_colours() {
        assert_eq!(Rgba::from_hex_str("#f0b429"), Some(Rgba::hex(0xf0b429)));
        assert_eq!(Rgba::from_hex_str("bad"), None);
    }

    #[test]
    fn accent_cycles_through_all_seven() {
        let mut a = AccentId::Yellow;
        for _ in 0..AccentId::ALL.len() {
            a = a.next();
        }
        assert_eq!(a, AccentId::Yellow);
    }
}
