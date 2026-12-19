//! Bilingual UI strings (English & Simplified Chinese) and formatting utilities.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LangPref {
    #[default]
    Auto,
    En,
    ZhCn,
}

impl LangPref {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::En,
            Self::En => Self::ZhCn,
            Self::ZhCn => Self::Auto,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    ZhCn,
}

impl Lang {
    pub fn resolve(pref: LangPref, profile_lang: &str) -> Self {
        match pref {
            LangPref::En => Self::En,
            LangPref::ZhCn => Self::ZhCn,
            LangPref::Auto => {
                if profile_lang.to_ascii_lowercase().starts_with("zh") {
                    Self::ZhCn
                } else {
                    Self::En
                }
            }
        }
    }

    pub fn t<'a>(self, en: &'a str, zh: &'a str) -> &'a str {
        match self {
            Self::En => en,
            Self::ZhCn => zh,
        }
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_relative_time(ts: Option<u64>, now: u64, lang: Lang) -> String {
    let Some(t) = ts else {
        return lang.t("Never", "未游玩").to_string();
    };
    if t == 0 || now < t {
        return lang.t("Just now", "刚刚").to_string();
    }
    let diff = now - t;
    if diff < 120 {
        lang.t("Just now", "刚刚").to_string()
    } else if diff < 3600 {
        let m = diff / 60;
        match lang {
            Lang::En => format!("{m}m ago"),
            Lang::ZhCn => format!("{m} 分钟前"),
        }
    } else if diff < 86_400 {
        let h = diff / 3600;
        match lang {
            Lang::En => format!("{h}h ago"),
            Lang::ZhCn => format!("{h} 小时前"),
        }
    } else if diff < 86_400 * 2 {
        lang.t("Yesterday", "昨天").to_string()
    } else {
        let d = diff / 86_400;
        match lang {
            Lang::En => format!("{d}d ago"),
            Lang::ZhCn => format!("{d} 天前"),
        }
    }
}

pub fn platform_label(platform: &str, lang: Lang) -> String {
    match platform {
        "" | "native" => lang.t("Native", "原生").to_string(),
        "port" => lang.t("Ports", "移植").to_string(),
        "portmaster" => "PortMaster".to_string(),
        "nes" => "NES / FC".to_string(),
        "snes" => "SNES / SFC".to_string(),
        "gb" => "Game Boy".to_string(),
        "gbc" => "Game Boy Color".to_string(),
        "gba" => "Game Boy Advance".to_string(),
        "nds" => "Nintendo DS".to_string(),
        "n64" => "Nintendo 64".to_string(),
        "psp" => "PSP".to_string(),
        "psx" => "PlayStation".to_string(),
        "pce" => "PC Engine".to_string(),
        "wswan" => "WonderSwan".to_string(),
        "dc" | "dreamcast" => "Dreamcast".to_string(),
        "md" | "megadrive" => "Mega Drive".to_string(),
        "arcade" => lang.t("Arcade", "街机").to_string(),
        "pico-8" | "pico8" => "PICO-8".to_string(),
        other => other.to_ascii_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_language_from_profile() {
        assert_eq!(Lang::resolve(LangPref::Auto, "zh-CN"), Lang::ZhCn);
        assert_eq!(Lang::resolve(LangPref::Auto, "en-US"), Lang::En);
        assert_eq!(Lang::resolve(LangPref::En, "zh-CN"), Lang::En);
    }

    #[test]
    fn formats_bytes_human_readably() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(52_428_800), "50.0 MB");
        assert_eq!(format_bytes(2_147_483_648), "2.0 GB");
    }

    #[test]
    fn formats_relative_times() {
        assert_eq!(format_relative_time(None, 1000, Lang::En), "Never");
        assert_eq!(format_relative_time(Some(950), 1000, Lang::ZhCn), "刚刚");
        assert_eq!(format_relative_time(Some(1000), 4600, Lang::En), "1h ago");
    }
}
