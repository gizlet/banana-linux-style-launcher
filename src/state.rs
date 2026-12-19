//! Persistent launcher preferences and deterministic shelf/library grouping.

use crate::audio::SoundPref;
use crate::host::AppInfo;
use crate::i18n::{Lang, LangPref, platform_label};
use crate::pinyin;
use crate::store::StorePick;
use crate::theme::{AccentId, Rgba, ThemeMode};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LibraryView {
    #[default]
    Carousel,
    Grid,
}

impl LibraryView {
    pub fn toggle(self) -> Self {
        match self {
            Self::Carousel => Self::Grid,
            Self::Grid => Self::Carousel,
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Carousel => lang.t("Carousel", "轮播"),
            Self::Grid => lang.t("Grid", "网格"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SortMode {
    #[default]
    Recent,
    Name,
    Installed,
}

impl SortMode {
    pub fn next(self) -> Self {
        match self {
            Self::Recent => Self::Name,
            Self::Name => Self::Installed,
            Self::Installed => Self::Recent,
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Recent => lang.t("Recent", "最近游玩"),
            Self::Name => lang.t("A-Z", "名称"),
            Self::Installed => lang.t("Installed", "安装时间"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SearchScope {
    #[default]
    All,
    Games,
    Apps,
    Favorites,
    Updates,
}

impl SearchScope {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Games,
        Self::Apps,
        Self::Favorites,
        Self::Updates,
    ];

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&s| s == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let i = Self::ALL.iter().position(|&s| s == self).unwrap_or(0);
        Self::ALL[(i + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::All => lang.t("All", "全部"),
            Self::Games => lang.t("Games", "游戏"),
            Self::Apps => lang.t("Apps", "应用"),
            Self::Favorites => lang.t("Favs", "收藏"),
            Self::Updates => lang.t("Updates", "可更新"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedState {
    pub seen_welcome: bool,
    pub theme: ThemeMode,
    pub accent: AccentId,
    pub lang: LangPref,
    pub sounds: SoundPref,
    pub bgm: bool,
    pub library_view: LibraryView,
    pub sort_mode: SortMode,
    pub favorites: BTreeSet<String>,
    pub pinned: BTreeSet<String>,
    pub hidden: BTreeSet<String>,
    pub show_hidden: bool,
    pub local_last_played: BTreeMap<String, u64>,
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
            bgm: false,
            library_view: LibraryView::Carousel,
            sort_mode: SortMode::Recent,
            favorites: BTreeSet::new(),
            pinned: BTreeSet::new(),
            hidden: BTreeSet::new(),
            show_hidden: false,
            local_last_played: BTreeMap::new(),
            last_shelf: "all".into(),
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

    pub fn toggle_pin(&mut self, app_id: &str) -> bool {
        if !self.pinned.remove(app_id) {
            self.pinned.insert(app_id.to_string());
            true
        } else {
            false
        }
    }

    pub fn toggle_hidden(&mut self, app_id: &str) -> bool {
        if !self.hidden.remove(app_id) {
            self.hidden.insert(app_id.to_string());
            true
        } else {
            false
        }
    }

    pub fn is_visible(&self, app_id: &str) -> bool {
        self.show_hidden || !self.hidden.contains(app_id)
    }

    pub fn record_local_play(&mut self, app_id: &str, ts: u64) {
        self.local_last_played.insert(app_id.to_string(), ts);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShelfKind {
    Favorites,
    Recent,
    AllApps,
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

    pub fn is_library_shelf(&self) -> bool {
        !matches!(
            self.kind,
            ShelfKind::StorePicks | ShelfKind::Tools | ShelfKind::AboutBanana
        )
    }

    pub fn item_count(&self, picks: &[StorePick]) -> usize {
        match self.kind {
            ShelfKind::StorePicks => picks.len(),
            ShelfKind::Tools => 6,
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

fn sort_indices(
    indices: &mut [usize],
    apps: &[AppInfo],
    pinned: &BTreeSet<String>,
    mode: SortMode,
    lang: Lang,
) {
    indices.sort_by(|&a, &b| {
        let pin_a = pinned.contains(&apps[a].id);
        let pin_b = pinned.contains(&apps[b].id);
        pin_b.cmp(&pin_a).then_with(|| match mode {
            SortMode::Recent => apps[b]
                .last_played_at
                .cmp(&apps[a].last_played_at)
                .then_with(|| {
                    apps[a]
                        .display_name(lang)
                        .to_lowercase()
                        .cmp(&apps[b].display_name(lang).to_lowercase())
                }),
            SortMode::Name => apps[a]
                .display_name(lang)
                .to_lowercase()
                .cmp(&apps[b].display_name(lang).to_lowercase())
                .then_with(|| apps[a].id.cmp(&apps[b].id)),
            SortMode::Installed => {
                apps[b]
                    .installed_at
                    .cmp(&apps[a].installed_at)
                    .then_with(|| {
                        apps[a]
                            .display_name(lang)
                            .to_lowercase()
                            .cmp(&apps[b].display_name(lang).to_lowercase())
                    })
            }
        })
    });
}

pub fn build_shelves(
    apps: &[AppInfo],
    saved: &SavedState,
    lang: Lang,
    kids_mode: bool,
) -> Vec<Shelf> {
    let mut shelves = Vec::new();
    let favorites = &saved.favorites;
    let pinned = &saved.pinned;
    let sort_mode = saved.sort_mode;

    // 1. Favorites (only shown once the user has favorited at least 1 visible app with Y)
    let mut fav_indices: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.is_service() && saved.is_visible(&a.id) && favorites.contains(&a.id))
        .map(|(i, _)| i)
        .collect();
    if !fav_indices.is_empty() {
        sort_indices(&mut fav_indices, apps, pinned, sort_mode, lang);
        shelves.push(Shelf {
            key: "favorites".into(),
            kind: ShelfKind::Favorites,
            title_en: "Favorites".into(),
            title_zh: "收藏夹".into(),
            subtitle_en: "Favorited with Y".into(),
            subtitle_zh: "按 Y 键收藏".into(),
            icon_key: "fav".into(),
            is_platform_icon: false,
            tint: Rgba::hex(0xe23d52),
            app_indices: fav_indices,
        });
    }

    // 2. Recently Played (only shown when at least 1 visible app has play history)
    let mut recent: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.is_service() && saved.is_visible(&a.id) && a.last_played_at.is_some())
        .map(|(i, _)| i)
        .collect();
    if !recent.is_empty() {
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
    }

    // 3. All Apps (always present so users immediately see every installed game & app)
    let mut all_apps: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.is_service() && saved.is_visible(&a.id))
        .map(|(i, _)| i)
        .collect();
    sort_indices(&mut all_apps, apps, pinned, sort_mode, lang);
    shelves.push(Shelf {
        key: "all".into(),
        kind: ShelfKind::AllApps,
        title_en: "All Library".into(),
        title_zh: "全部应用".into(),
        subtitle_en: "All Games & Apps".into(),
        subtitle_zh: "本机全部游戏与应用".into(),
        icon_key: "collection".into(),
        is_platform_icon: false,
        tint: Rgba::hex(0x3d9e9a),
        app_indices: all_apps,
    });

    // 4. Games (shown whenever at least 1 visible game is installed)
    let mut games: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| a.is_game() && saved.is_visible(&a.id))
        .map(|(i, _)| i)
        .collect();
    if !games.is_empty() {
        sort_indices(&mut games, apps, pinned, sort_mode, lang);
        shelves.push(Shelf {
            key: "games".into(),
            kind: ShelfKind::Games,
            title_en: "Games".into(),
            title_zh: "游戏库".into(),
            subtitle_en: "Gizlet OS Games".into(),
            subtitle_zh: "质子 OS 游戏".into(),
            icon_key: "gamepad".into(),
            is_platform_icon: false,
            tint: Rgba::hex(0x2eae62),
            app_indices: games,
        });
    }

    // 5. Apps (shown whenever at least 1 visible non-game app is installed)
    let mut app_list: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.is_service() && !a.is_game() && saved.is_visible(&a.id))
        .map(|(i, _)| i)
        .collect();
    if !app_list.is_empty() {
        sort_indices(&mut app_list, apps, pinned, sort_mode, lang);
        shelves.push(Shelf {
            key: "apps".into(),
            kind: ShelfKind::Apps,
            title_en: "Apps".into(),
            title_zh: "工具与应用".into(),
            subtitle_en: "Tools & Media".into(),
            subtitle_zh: "效率与影音应用".into(),
            icon_key: "apps".into(),
            is_platform_icon: false,
            tint: Rgba::hex(0x5c86e0),
            app_indices: app_list,
        });
    }

    // 6. Dynamic Platform shelves (non-native platforms present on the handheld)
    let mut by_platform: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, a) in apps.iter().enumerate() {
        if a.is_service() || !saved.is_visible(&a.id) {
            continue;
        }
        let p = a.platform.trim().to_ascii_lowercase();
        if !p.is_empty() && p != "native" {
            by_platform.entry(p).or_default().push(i);
        }
    }
    for (platform, mut indices) in by_platform {
        sort_indices(&mut indices, apps, pinned, sort_mode, lang);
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

    // 7. Services (when any services exist and not in kids mode)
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

    // 8. Gizlet Store (hidden in kids mode)
    if !kids_mode {
        shelves.push(Shelf {
            key: "store".into(),
            kind: ShelfKind::StorePicks,
            title_en: "Gizlet Store".into(),
            title_zh: "Gizlet 商店".into(),
            subtitle_en: "Browse & Install".into(),
            subtitle_zh: "浏览、安装与更新".into(),
            icon_key: "store".into(),
            is_platform_icon: false,
            tint: Rgba::hex(0xf0832c),
            app_indices: Vec::new(),
        });
    }

    // 9. System Tools (Files, Save Vault, Storage & Packages, Downloads, Now Playing, Settings)
    if !kids_mode {
        shelves.push(Shelf {
            key: "tools".into(),
            kind: ShelfKind::Tools,
            title_en: "Device Tools".into(),
            title_zh: "设备工具".into(),
            subtitle_en: "Files | Saves | Settings".into(),
            subtitle_zh: "文件 · 存档 · 存储与设置".into(),
            icon_key: "tools".into(),
            is_platform_icon: false,
            tint: Rgba::hex(0xa07ad4),
            app_indices: Vec::new(),
        });
    }

    // 10. About BananaOS & Attribution
    shelves.push(Shelf {
        key: "about".into(),
        kind: ShelfKind::AboutBanana,
        title_en: "About BananaOS".into(),
        title_zh: "关于 BananaOS".into(),
        subtitle_en: "Style Inspiration & Credits".into(),
        subtitle_zh: "风格致敬 · 官网 · 许可说明".into(),
        icon_key: "banana".into(),
        is_platform_icon: false,
        tint: Rgba::hex(0xf0b429),
        app_indices: Vec::new(),
    });

    shelves
}

pub fn filter_apps(
    apps: &[AppInfo],
    saved: &SavedState,
    scope: SearchScope,
    query: &str,
    letter: Option<char>,
) -> Vec<usize> {
    let q = query.trim().to_ascii_lowercase();
    let mut out: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.is_service() && saved.is_visible(&a.id))
        .filter(|(_, a)| match scope {
            SearchScope::All => true,
            SearchScope::Games => a.is_game(),
            SearchScope::Apps => !a.is_game(),
            SearchScope::Favorites => saved.favorites.contains(&a.id),
            SearchScope::Updates => a.has_update,
        })
        .filter(|(_, a)| {
            if let Some(ch) = letter {
                let en_init = pinyin::text_initial(&a.name);
                let zh_init = a.localized_name.as_deref().and_then(pinyin::text_initial);
                if ch == '#' {
                    if en_init.is_some() || zh_init.is_some() {
                        return false;
                    }
                } else if en_init != Some(ch) && zh_init != Some(ch) {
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
    out.sort_by(|&a, &b| {
        let pin_a = saved.pinned.contains(&apps[a].id);
        let pin_b = saved.pinned.contains(&apps[b].id);
        pin_b
            .cmp(&pin_a)
            .then_with(|| apps[a].name.cmp(&apps[b].name))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::HostClient;

    #[test]
    fn builds_dynamic_platform_and_core_shelves_without_empty_clutter() {
        let mut host = HostClient::standalone("en");
        let apps = host.apps_list(true, false).unwrap();
        let mut saved = SavedState::default();
        let shelves_no_fav = build_shelves(&apps, &saved, Lang::En, false);
        assert!(
            !shelves_no_fav
                .iter()
                .any(|s| s.kind == ShelfKind::Favorites),
            "empty Favorites shelf should stay hidden until first favorite"
        );
        assert!(
            shelves_no_fav
                .iter()
                .any(|s| s.kind == ShelfKind::AllApps && s.app_indices.len() == 10)
        );

        saved.favorites.insert("io.gizlet.overeaten".into());
        saved.pinned.insert("io.gizlet.supertux".into());
        saved.hidden.insert("io.gizlet.bud-office".into());
        let shelves = build_shelves(&apps, &saved, Lang::En, false);
        assert!(
            shelves
                .iter()
                .any(|s| s.kind == ShelfKind::Favorites && s.app_indices.len() == 1)
        );
        let all = shelves
            .iter()
            .find(|s| s.kind == ShelfKind::AllApps)
            .unwrap();
        // Hidden app excluded; pinned SuperTux floats to index 0!
        assert_eq!(all.app_indices.len(), 9);
        assert_eq!(apps[all.app_indices[0]].id, "io.gizlet.supertux");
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

        // Enabling show_hidden brings Bud Office back
        saved.show_hidden = true;
        let shelves_revealed = build_shelves(&apps, &saved, Lang::En, false);
        let all_revealed = shelves_revealed
            .iter()
            .find(|s| s.kind == ShelfKind::AllApps)
            .unwrap();
        assert_eq!(all_revealed.app_indices.len(), 10);
    }

    #[test]
    fn kids_mode_hides_store_services_and_tools() {
        let mut host = HostClient::standalone("en");
        let apps = host.apps_list(true, false).unwrap();
        let saved = SavedState::default();
        let shelves = build_shelves(&apps, &saved, Lang::En, true);
        assert!(!shelves.iter().any(|s| s.kind == ShelfKind::StorePicks));
        assert!(!shelves.iter().any(|s| s.kind == ShelfKind::Services));
        assert!(!shelves.iter().any(|s| s.kind == ShelfKind::Tools));
    }

    #[test]
    fn search_filters_by_scope_query_and_english_or_pinyin_letter() {
        let mut host = HostClient::standalone("en");
        let apps = host.apps_list(true, false).unwrap();
        let mut saved = SavedState::default();
        saved.favorites.insert("io.gizlet.overeaten".into());
        assert_eq!(
            filter_apps(&apps, &saved, SearchScope::All, "吃吃", None).len(),
            1
        );
        // 'C' matches Chinese Pinyin initials: 吃吃吃 (Overeaten) & 超级企鹅 (SuperTux)
        let by_c = filter_apps(&apps, &saved, SearchScope::All, "", Some('C'));
        assert!(by_c.iter().any(|&i| apps[i].id == "io.gizlet.overeaten"));
        assert!(by_c.iter().any(|&i| apps[i].id == "io.gizlet.supertux"));
        // 'F' matches 方块世界 (Rustcraft)
        let by_f = filter_apps(&apps, &saved, SearchScope::All, "", Some('F'));
        assert!(by_f.iter().any(|&i| apps[i].id == "io.gizlet.rustcraft"));
        // 'R' still matches English Rustcraft
        assert_eq!(
            filter_apps(&apps, &saved, SearchScope::All, "", Some('R')).len(),
            1
        );
        assert_eq!(
            filter_apps(&apps, &saved, SearchScope::All, "gba", None).len(),
            1
        );
        assert_eq!(
            filter_apps(&apps, &saved, SearchScope::Favorites, "", None).len(),
            1
        );
        assert_eq!(
            filter_apps(&apps, &saved, SearchScope::Updates, "", None).len(),
            2
        );
        assert_eq!(
            filter_apps(&apps, &saved, SearchScope::Games, "", None).len(),
            7
        );
        assert_eq!(
            filter_apps(&apps, &saved, SearchScope::Apps, "", None).len(),
            3
        );
    }
}
