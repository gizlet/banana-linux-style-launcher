//! Persistent launcher preferences and deterministic shelf/library grouping.

use crate::audio::SoundPref;
use crate::host::AppInfo;
use crate::i18n::{Lang, LangPref, platform_label};
use crate::store::StorePick;
use crate::theme::{AccentId, Rgba, ThemeMode};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedState {
    pub seen_welcome: bool,
    pub theme: ThemeMode,
    pub accent: AccentId,
    pub lang: LangPref,
    pub sounds: SoundPref,
    pub favorites: BTreeSet<String>,
    pub last_shelf: String,
    pub last_app_id: Option<String>,
}

impl Default for SavedState {
    fn default() -> Self {
        Self {
            seen_welcome: false,
            theme: ThemeMode::Dark,
            accent: AccentId::Yellow,
            lang: LangPref::Auto,
            sounds: SoundPref::Auto,
            favorites: BTreeSet::new(),
            last_shelf: "games".into(),
            last_app_id: None,
        }
    }
}

impl SavedState {
    pub fn storage_path() -> Option<PathBuf> {
        if let Some(save) = std::env::var_os("GIZLET_SAVE_DIR").filter(|p| !p.is_empty()) {
            return Some(PathBuf::from(save).join("banana-launcher-state.json"));
        }
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|p| !p.is_empty()) {
            return Some(
                PathBuf::from(xdg)
                    .join("banana-style-launcher")
                    .join("state.json"),
            );
        }
        std::env::var_os("HOME").filter(|p| !p.is_empty()).map(|h| {
            PathBuf::from(h)
                .join(".config")
                .join("banana-style-launcher")
                .join("state.json")
        })
    }

    pub fn load(profile_theme: &str) -> Self {
        if let Some(path) = Self::storage_path()
            && let Ok(bytes) = std::fs::read(&path)
            && let Ok(parsed) = serde_json::from_slice::<Self>(&bytes)
        {
            return parsed;
        }
        let mut s = Self::default();
        if profile_theme.eq_ignore_ascii_case("light") {
            s.theme = ThemeMode::Light;
        }
        s
    }

    pub fn save(&self) {
        let Some(path) = Self::storage_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(json) = serde_json::to_vec_pretty(self) else {
            return;
        };
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    pub fn toggle_favorite(&mut self, app_id: &str) -> bool {
        if !self.favorites.remove(app_id) {
            self.favorites.insert(app_id.to_string());
            true
        } else {
            false
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShelfKind {
    Favorites,
    Recent,
    Games,
    Apps,
    Platform(String),
    Services,
    StorePicks,
    Tools,
    AboutBanana,
}

#[derive(Clone, Debug)]
pub struct Shelf {
    pub key: String,
    pub kind: ShelfKind,
    pub title_en: String,
    pub title_zh: String,
    pub subtitle_en: String,
    pub subtitle_zh: String,
    /// Icon key under `assets/icons/<key>.png`, `assets/platforms/<key>.png`, or `"banana"`.
    pub icon_key: String,
    pub is_platform_icon: bool,
    pub tint: Rgba,
    /// Indices into `apps` belonging to this shelf.
    pub app_indices: Vec<usize>,
}

impl Shelf {
    pub fn title(&self, lang: Lang) -> &str {
        lang.t(&self.title_en, &self.title_zh)
    }

    pub fn subtitle(&self, lang: Lang) -> &str {
        lang.t(&self.subtitle_en, &self.subtitle_zh)
    }

    pub fn item_count(&self, picks: &[StorePick]) -> usize {
        match self.kind {
            ShelfKind::StorePicks => picks.len(),
            ShelfKind::Tools => 5,
            ShelfKind::AboutBanana => 1,
            _ => self.app_indices.len(),
        }
    }
}

fn platform_tint_and_icon(platform: &str) -> (Rgba, &'static str, bool) {
    match platform {
        "port" | "portmaster" => (Rgba::hex(0xe08a4e), "ports", false),
        "nes" => (Rgba::hex(0xe25a5a), "nes", true),
        "snes" => (Rgba::hex(0xa07ad4), "snes", true),
        "gb" => (Rgba::hex(0x8a9144), "gb", true),
        "gbc" => (Rgba::hex(0x2eae62), "gbc", true),
        "gba" => (Rgba::hex(0x8b6ad8), "gba", true),
        "nds" => (Rgba::hex(0x3d9e9a), "nds", true),
        "n64" => (Rgba::hex(0x6d8a58), "n64", true),
        "psp" => (Rgba::hex(0x4a9fe0), "psp", true),
        "psx" => (Rgba::hex(0x5c86e0), "psx", true),
        "md" | "megadrive" => (Rgba::hex(0x2eabc8), "megadrive", true),
        "arcade" => (Rgba::hex(0xe8a020), "arcade", true),
        "pico-8" | "pico8" => (Rgba::hex(0xec6fa8), "pico-8", true),
        "pce" | "wswan" | "dc" | "dreamcast" => (Rgba::hex(0x3d9e9a), "handheld", false),
        _ => (Rgba::hex(0x5c86e0), "cart", false),
    }
}

pub fn build_shelves(
    apps: &[AppInfo],
    favorites: &BTreeSet<String>,
    kids_mode: bool,
) -> Vec<Shelf> {
    let mut shelves = Vec::new();

    // 1. Favorites
    let mut fav_indices: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.is_service() && favorites.contains(&a.id))
        .map(|(i, _)| i)
        .collect();
    fav_indices.sort_by(|&a, &b| apps[a].name.cmp(&apps[b].name));
    shelves.push(Shelf {
        key: "favorites".into(),
        kind: ShelfKind::Favorites,
        title_en: "Favorites".into(),
        title_zh: "收藏夹".into(),
        subtitle_en: "Pinned with Y".into(),
        subtitle_zh: "按 Y 键收藏".into(),
        icon_key: "fav".into(),
        is_platform_icon: false,
        tint: Rgba::hex(0xe23d52),
        app_indices: fav_indices,
    });

    // 2. Recently Played
    let mut recent: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.is_service() && a.last_played_at.is_some())
        .map(|(i, _)| i)
        .collect();
    recent.sort_by(|&a, &b| apps[b].last_played_at.cmp(&apps[a].last_played_at));
    shelves.push(Shelf {
        key: "recent".into(),
        kind: ShelfKind::Recent,
        title_en: "Recently Played".into(),
        title_zh: "最近游玩".into(),
        subtitle_en: "Jump back in".into(),
        subtitle_zh: "快速继续游玩".into(),
        icon_key: "recent".into(),
        is_platform_icon: false,
        tint: Rgba::hex(0xe8a33d),
        app_indices: recent,
    });

    // 3. Games
    let mut games: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| a.is_game())
        .map(|(i, _)| i)
        .collect();
    games.sort_by(|&a, &b| {
        apps[b]
            .last_played_at
            .cmp(&apps[a].last_played_at)
            .then_with(|| apps[a].name.cmp(&apps[b].name))
    });
    shelves.push(Shelf {
        key: "games".into(),
        kind: ShelfKind::Games,
        title_en: "Games".into(),
        title_zh: "游戏库".into(),
        subtitle_en: "Gizlet OS Library".into(),
        subtitle_zh: "Gizlet OS 游戏".into(),
        icon_key: "gamepad".into(),
        is_platform_icon: false,
        tint: Rgba::hex(0x3d9e9a),
        app_indices: games,
    });

    // 4. Apps
    let mut app_list: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.is_service() && !a.is_game())
        .map(|(i, _)| i)
        .collect();
    app_list.sort_by(|&a, &b| {
        apps[b]
            .last_played_at
            .cmp(&apps[a].last_played_at)
            .then_with(|| apps[a].name.cmp(&apps[b].name))
    });
    shelves.push(Shelf {
        key: "apps".into(),
        kind: ShelfKind::Apps,
        title_en: "Apps".into(),
        title_zh: "应用".into(),
        subtitle_en: "Tools & Media".into(),
        subtitle_zh: "工具与影音".into(),
        icon_key: "apps".into(),
        is_platform_icon: false,
        tint: Rgba::hex(0x5c86e0),
        app_indices: app_list,
    });

    // 5. Dynamic Platform shelves (non-native platforms present on the handheld)
    let mut by_platform: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, a) in apps.iter().enumerate() {
        if a.is_service() {
            continue;
        }
        let p = a.platform.trim().to_ascii_lowercase();
        if !p.is_empty() && p != "native" {
            by_platform.entry(p).or_default().push(i);
        }
    }
    for (platform, mut indices) in by_platform {
        indices.sort_by(|&a, &b| apps[a].name.cmp(&apps[b].name));
        let (tint, icon_key, is_platform_icon) = platform_tint_and_icon(&platform);
        shelves.push(Shelf {
            key: format!("plat:{platform}"),
            kind: ShelfKind::Platform(platform.clone()),
            title_en: platform_label(&platform, Lang::En),
            title_zh: platform_label(&platform, Lang::ZhCn),
            subtitle_en: "Platform Shelf".into(),
            subtitle_zh: "平台分类".into(),
            icon_key: icon_key.into(),
            is_platform_icon,
            tint,
            app_indices: indices,
        });
    }

    // 6. Services (when any services exist and not in kids mode)
    let services: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| a.is_service())
        .map(|(i, _)| i)
        .collect();
    if !kids_mode && !services.is_empty() {
        shelves.push(Shelf {
            key: "services".into(),
            kind: ShelfKind::Services,
            title_en: "Services".into(),
            title_zh: "后台服务".into(),
            subtitle_en: "Background Daemons".into(),
            subtitle_zh: "系统与网络服务".into(),
            icon_key: "gear".into(),
            is_platform_icon: false,
            tint: Rgba::hex(0x6d8a58),
            app_indices: services,
        });
    }

    // 7. Store Picks (hidden in kids mode)
    if !kids_mode {
        shelves.push(Shelf {
            key: "store".into(),
            kind: ShelfKind::StorePicks,
            title_en: "Gizlet Store".into(),
            title_zh: "Gizlet 商店".into(),
            subtitle_en: "Popular Picks".into(),
            subtitle_zh: "热门应用与游戏".into(),
            icon_key: "store".into(),
            is_platform_icon: false,
            tint: Rgba::hex(0xf0832c),
            app_indices: Vec::new(),
        });
    }

    // 8. System Tools (Files, Save Vault, Storage & Packages, Downloads, Now Playing)
    if !kids_mode {
        shelves.push(Shelf {
            key: "tools".into(),
            kind: ShelfKind::Tools,
            title_en: "Device Tools".into(),
            title_zh: "设备工具".into(),
            subtitle_en: "Files · Saves · Storage".into(),
            subtitle_zh: "文件 · 存档 · 存储与下载".into(),
            icon_key: "tools".into(),
            is_platform_icon: false,
            tint: Rgba::hex(0xa07ad4),
            app_indices: Vec::new(),
        });
    }

    // 9. About BananaOS & Attribution
    shelves.push(Shelf {
        key: "about".into(),
        kind: ShelfKind::AboutBanana,
        title_en: "About BananaOS".into(),
        title_zh: "关于 BananaOS".into(),
        subtitle_en: "Style Inspiration & Credits".into(),
        subtitle_zh: "设计致敬 · 官网 · 许可说明".into(),
        icon_key: "banana".into(),
        is_platform_icon: false,
        tint: Rgba::hex(0xf0b429),
        app_indices: Vec::new(),
    });

    shelves
}

pub fn filter_apps(apps: &[AppInfo], query: &str, letter: Option<char>) -> Vec<usize> {
    let q = query.trim().to_ascii_lowercase();
    let mut out: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.is_service())
        .filter(|(_, a)| {
            if let Some(ch) = letter {
                let first = a
                    .name
                    .chars()
                    .next()
                    .map(|c| c.to_ascii_uppercase())
                    .unwrap_or('#');
                if ch == '#' {
                    if first.is_ascii_alphabetic() {
                        return false;
                    }
                } else if first != ch {
                    return false;
                }
            }
            if q.is_empty() {
                return true;
            }
            a.name.to_ascii_lowercase().contains(&q)
                || a.localized_name
                    .as_deref()
                    .is_some_and(|z| z.to_ascii_lowercase().contains(&q))
                || a.platform.to_ascii_lowercase().contains(&q)
                || a.id.to_ascii_lowercase().contains(&q)
        })
        .map(|(i, _)| i)
        .collect();
    out.sort_by(|&a, &b| apps[a].name.cmp(&apps[b].name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::HostClient;

    #[test]
    fn builds_dynamic_platform_and_core_shelves() {
        let mut host = HostClient::standalone("en");
        let apps = host.apps_list(true, false).unwrap();
        let mut favs = BTreeSet::new();
        favs.insert("io.gizlet.overeaten".into());
        let shelves = build_shelves(&apps, &favs, false);

        assert!(
            shelves
                .iter()
                .any(|s| s.kind == ShelfKind::Favorites && s.app_indices.len() == 1)
        );
        assert!(
            shelves
                .iter()
                .any(|s| s.kind == ShelfKind::Games && s.app_indices.len() == 7)
        );
        assert!(
            shelves
                .iter()
                .any(|s| s.kind == ShelfKind::Platform("gba".into()))
        );
        assert!(
            shelves
                .iter()
                .any(|s| s.kind == ShelfKind::Platform("nes".into()))
        );
        assert!(shelves.iter().any(|s| s.kind == ShelfKind::Services));
        assert!(shelves.iter().any(|s| s.kind == ShelfKind::StorePicks));
        assert!(shelves.iter().any(|s| s.kind == ShelfKind::Tools));
        assert!(shelves.iter().any(|s| s.kind == ShelfKind::AboutBanana));
    }

    #[test]
    fn kids_mode_hides_store_services_and_tools() {
        let mut host = HostClient::standalone("en");
        let apps = host.apps_list(true, false).unwrap();
        let shelves = build_shelves(&apps, &BTreeSet::new(), true);
        assert!(!shelves.iter().any(|s| s.kind == ShelfKind::StorePicks));
        assert!(!shelves.iter().any(|s| s.kind == ShelfKind::Services));
        assert!(!shelves.iter().any(|s| s.kind == ShelfKind::Tools));
    }

    #[test]
    fn search_filters_by_query_and_letter() {
        let mut host = HostClient::standalone("en");
        let apps = host.apps_list(true, false).unwrap();
        assert_eq!(filter_apps(&apps, "吃吃", None).len(), 1);
        assert_eq!(filter_apps(&apps, "", Some('R')).len(), 1);
        assert_eq!(filter_apps(&apps, "gba", None).len(), 1);
    }
}
