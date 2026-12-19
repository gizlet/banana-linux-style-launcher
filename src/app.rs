//! Complete launcher state machine and input controller.
//!
//! Handles Home shelves, Library browsing, Search/A-Z filter, Store Picks,
//! Tools (External Files, Save Vault, Storage & Packages, Downloads, Now Playing),
//! BananaOS-style 6-card System Settings grid, START Quick Menu, App Options modal,
//! first-run BananaOS attribution welcome modal, and About BananaOS & Credits screen.

use crate::audio::Cue;
use crate::host::{
    AppInfo, DeviceStatus, DownloadJob, ExternalVolume, FsEntry, HostClient, HostError, HostEvent,
    RunMode, SaveEntry, StorageReport,
};
use crate::i18n::{Lang, format_bytes};
use crate::qr::QrMatrix;
use crate::state::{
    LibraryView, SavedState, SearchScope, Shelf, ShelfKind, build_shelves, filter_apps,
};
use crate::store::{StoreActionResult, StoreActionUpdate, StorePick, StoreTab};
use crate::theme::{Palette, ease_out_cubic};
use gizlet_device_input::Button;
use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};

pub const BANANA_WEBSITE: &str = "https://bananaos-cfw.dev";
pub const BANANA_GITHUB: &str = "https://github.com/Bananalinux/BananaLinux";

/// Static Chinese UI characters pre-baked into the CJK pixel font atlas at boot
/// to avoid mid-frame atlas rebuild spikes on handheld GPUs.
pub const SCREEN_TITLES_ZH_SEED: &str = "°·×—•…→▶▸▾◀★☆♪✕、。一三上下不与世个中为主义之乐二于云享亮介从代以件任份企休体作使例依保停储像儿先入全公六共关其具内出分切列刚创删到制前力办加务动助包匹区协单占卡即卷卸原及双取口只可台司吃合后含启商器回图在地块型士声备复外大天夹始媒子字存孤安完官定实客室宫宿导寿射将小就屏展工已幕平并序库应店度建开式强当录影往循快态恢情意戏成或户所打扫拉择持挂按换据捷授掌排接控搜播操支收放效敬数整文新方无时明星映昨是显暂暗更最有服未本机权材条板析果架查标格案档检植模次欢款歌正母沙没法浅浏消清游源漂演灯热牙物状王玩理生用电界的盒盘目直看眠码确示离积移程空立童端第筛签管箱类精系素索级线组绍结络统继绪续维网置群胃能自至致色节芽菜蓝蕉藏行街表袋装要视览言计认议许设试该详语误说请读调谢货质超跳转轻载输达迎运近返进远连退选速造遵部配量钟锁错键门闭间队限除险需震静面音页项预频题风餐香骑鹅默（），：「」引导步骤步即可未连接宿主代理先体验再切替好偏保存下效生轮播网格排序视图名称安装时间全部应用二次启动直接打开主屏桌面切换只读弹窗提交刷成失败正在准备升级获取效效率工具箱置顶隐藏取消解锁音乐背景旋律拼音首字";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    SetupGuide,
    Home,
    Library,
    StorePicks,
    Search,
    Tools,
    Files,
    Saves,
    Storage,
    Downloads,
    NowPlaying,
    SettingsGrid,
    AboutBanana,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Modal {
    None,
    Welcome,
    QuickMenu { cursor: usize },
    AppOptions { app_idx: usize, cursor: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickItem {
    Volume,
    Brightness,
    LibraryView,
    SortMode,
    Theme,
    Accent,
    Language,
    Sounds,
    MenuMusic,
    HiddenApps,
    OpenStore,
    SettingsGrid,
    DeviceTools,
    Profiles,
    Sleep,
    PowerMenu,
    HomeSetupGuide,
    SystemHome,
    AboutBanana,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppOption {
    LaunchOrResume,
    ToggleFavorite,
    TogglePin,
    ToggleHide,
    SystemDetail,
    CheckUpdates,
    ExportSaves,
    ClearSaves,
    Uninstall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsCard {
    pub target: &'static str,
    pub icon_key: &'static str,
    pub title_en: &'static str,
    pub title_zh: &'static str,
    pub desc_en: &'static str,
    pub desc_zh: &'static str,
}

pub const SETTINGS_CARDS: [SettingsCard; 6] = [
    SettingsCard {
        target: "settings/display",
        icon_key: "picture",
        title_en: "Display & Sound",
        title_zh: "显示与声音",
        desc_en: "brightness, audio, volume",
        desc_zh: "亮度、音效与音频输出",
    },
    SettingsCard {
        target: "settings/wifi",
        icon_key: "phone",
        title_en: "Wi-Fi & Network",
        title_zh: "网络与蓝牙",
        desc_en: "wi-fi, bluetooth, LAN",
        desc_zh: "无线网络、蓝牙与远程连接",
    },
    SettingsCard {
        target: "settings/controls",
        icon_key: "gamepad",
        title_en: "Controls",
        title_zh: "按键控制",
        desc_en: "mapping, A/B swap, rumble",
        desc_zh: "按键映射、震动与灯效",
    },
    SettingsCard {
        target: "settings/profiles",
        icon_key: "handheld",
        title_en: "Profiles & Home",
        title_zh: "档案与启动器",
        desc_en: "home launcher, kids mode",
        desc_zh: "主屏启动器与儿童模式",
    },
    SettingsCard {
        target: "settings/storage",
        icon_key: "cart",
        title_en: "Storage & Store",
        title_zh: "存储与运行时",
        desc_en: "space, runtimes, updates",
        desc_zh: "存储占用、共享运行时",
    },
    SettingsCard {
        target: "settings/system",
        icon_key: "gear",
        title_en: "System & Power",
        title_zh: "系统与更新",
        desc_en: "language, time, OTA update",
        desc_zh: "语言、时区与系统更新",
    },
];

pub const SEARCH_LETTERS: [Option<char>; 28] = [
    None,
    Some('A'),
    Some('B'),
    Some('C'),
    Some('D'),
    Some('E'),
    Some('F'),
    Some('G'),
    Some('H'),
    Some('I'),
    Some('J'),
    Some('K'),
    Some('L'),
    Some('M'),
    Some('N'),
    Some('O'),
    Some('P'),
    Some('Q'),
    Some('R'),
    Some('S'),
    Some('T'),
    Some('U'),
    Some('V'),
    Some('W'),
    Some('X'),
    Some('Y'),
    Some('Z'),
    Some('#'),
];

pub struct Toast {
    pub text: String,
    pub is_error: bool,
    pub ttl: f32,
}

pub struct LauncherApp {
    pub host: HostClient,
    pub saved: SavedState,
    pub persist_state: bool,
    pub apps: Vec<AppInfo>,
    pub apps_error: Option<String>,
    pub shelves: Vec<Shelf>,
    pub status: DeviceStatus,
    pub downloads: Vec<DownloadJob>,
    pub store_picks: Vec<StorePick>,
    pub store_loaded: bool,

    pub screen: Screen,
    pub modal: Modal,
    pub should_exit: bool,
    pub exit_code: i32,
    pub secondary_launch_id: Option<String>,
    pub pending_store_action: Option<(String, Option<String>, String)>,
    pub store_busy: bool,
    pub store_status_text: Option<String>,
    pub other_audio: bool,

    // Home & Library cursors + eased scroll animations
    pub shelf_idx: usize,
    pub shelf_scroll_from: f32,
    pub shelf_scroll_t: f32,
    pub lib_idx: usize,
    pub lib_scroll_from: f32,
    pub lib_scroll_t: f32,
    pub lib_grid_cols: usize,

    // Store browser state
    pub store_tab: StoreTab,
    pub pick_idx: usize,
    pub pick_scroll_from: f32,
    pub pick_scroll_t: f32,

    // Search screen state
    pub search_scope: SearchScope,
    pub search_letter_idx: usize,
    pub search_results: Vec<usize>,
    pub search_cursor: usize,

    // Tools & sub-screens state
    pub tools_cursor: usize,
    pub settings_cursor: usize,
    pub grid_cols: usize,

    // Files browser (`fs.external`)
    pub volumes: Vec<ExternalVolume>,
    pub vol_idx: usize,
    pub fs_path: Vec<String>,
    pub fs_entries: Vec<FsEntry>,
    pub fs_cursor: usize,
    pub fs_error: Option<String>,

    // Save vault (`saves.manage`)
    pub saves: Vec<SaveEntry>,
    pub saves_cursor: usize,
    pub saves_error: Option<String>,

    // Storage (`packages.manage`)
    pub storage: Option<StorageReport>,
    pub storage_cursor: usize,
    pub storage_error: Option<String>,

    // Downloads cursor
    pub downloads_cursor: usize,

    // About BananaOS tab (0 = Overview & QR, 1 = Third-Party Licenses)
    pub about_tab: usize,
    pub about_qr_github: bool,
    pub qr_website: Option<QrMatrix>,
    pub qr_github: Option<QrMatrix>,

    // Visual timing & feedback
    pub elapsed: f32,
    pub transition_t: f32,
    pub toast: Option<Toast>,
    pub pending_cues: Vec<Cue>,
}

impl LauncherApp {
    pub fn new(mut host: HostClient, persist_state: bool, suppress_welcome: bool) -> Self {
        let profile_theme = host.hello().profile.theme.clone();
        let mut saved = if persist_state {
            SavedState::load(&profile_theme)
        } else {
            let mut s = SavedState::default();
            if profile_theme.eq_ignore_ascii_case("light") {
                s.theme = crate::theme::ThemeMode::Light;
            }
            s
        };

        let unconnected = host.is_unconnected();
        let (mut apps, apps_error) = if unconnected {
            (Vec::new(), None)
        } else {
            match host.apps_list(true, false) {
                Ok(list) => (list, None),
                Err(err) if err.code == "permission_denied" => (
                    Vec::new(),
                    Some(
                        "Allow \"Read installed apps\" in this launcher's details, or press FN > Quit."
                            .into(),
                    ),
                ),
                Err(err) => (Vec::new(), Some(err.to_string())),
            }
        };
        // Merge locally recorded play history (used by Secondary launch mode so Recents stay fresh).
        for app in &mut apps {
            if let Some(&ts) = saved.local_last_played.get(&app.id) {
                app.last_played_at = Some(app.last_played_at.map_or(ts, |prev| prev.max(ts)));
            }
        }
        let status = if unconnected {
            DeviceStatus::default()
        } else {
            host.status_get().unwrap_or_default()
        };
        let downloads = if unconnected {
            Vec::new()
        } else {
            host.downloads_list().unwrap_or_default()
        };
        let kids = host.kids_mode();
        let init_lang = Lang::resolve(saved.lang, &host.hello().profile.language);
        let shelves = build_shelves(&apps, &saved, init_lang, kids);

        // Restore focus from return_context.app_id when returning from a launched app.
        let mut screen = if unconnected {
            Screen::SetupGuide
        } else {
            Screen::Home
        };
        let mut shelf_idx = shelves
            .iter()
            .position(|s| {
                s.key == saved.last_shelf && (!s.is_library_shelf() || !s.app_indices.is_empty())
            })
            .or_else(|| {
                shelves
                    .iter()
                    .position(|s| s.kind == ShelfKind::AllApps && !s.app_indices.is_empty())
            })
            .or_else(|| {
                shelves
                    .iter()
                    .position(|s| s.kind == ShelfKind::Games && !s.app_indices.is_empty())
            })
            .or_else(|| shelves.iter().position(|s| s.kind == ShelfKind::AllApps))
            .unwrap_or(0);
        let mut lib_idx = 0usize;

        if !unconnected
            && let Some(rc) = host.hello().return_context.clone()
            && !rc.app_id.is_empty()
            && let Some(app_pos) = apps.iter().position(|a| a.id == rc.app_id)
        {
            if let Some(si) = shelves
                .iter()
                .position(|s| s.key == saved.last_shelf && s.app_indices.contains(&app_pos))
                .or_else(|| {
                    shelves.iter().position(|s| {
                        matches!(
                            s.kind,
                            ShelfKind::AllApps
                                | ShelfKind::Games
                                | ShelfKind::Apps
                                | ShelfKind::Recent
                                | ShelfKind::Favorites
                        ) && s.app_indices.contains(&app_pos)
                    })
                })
            {
                shelf_idx = si;
                lib_idx = shelves[si]
                    .app_indices
                    .iter()
                    .position(|&i| i == app_pos)
                    .unwrap_or(0);
                screen = Screen::Library;
            }
            saved.last_app_id = Some(rc.app_id);
        }

        let modal = if !unconnected && !suppress_welcome && !saved.seen_welcome {
            Modal::Welcome
        } else {
            Modal::None
        };

        let search_results = filter_apps(&apps, &saved, SearchScope::All, "", None);
        let store_picks = if host.is_standalone() {
            crate::store::sample_picks()
        } else {
            Vec::new()
        };
        let store_loaded = host.is_standalone();

        Self {
            host,
            saved,
            persist_state,
            apps,
            apps_error,
            shelves,
            status,
            downloads,
            store_picks,
            store_loaded,
            screen,
            modal,
            should_exit: false,
            exit_code: 0,
            secondary_launch_id: None,
            pending_store_action: None,
            store_busy: false,
            store_status_text: None,
            other_audio: false,
            shelf_idx,
            shelf_scroll_from: shelf_idx as f32,
            shelf_scroll_t: 1.0,
            lib_idx,
            lib_scroll_from: lib_idx as f32,
            lib_scroll_t: 1.0,
            lib_grid_cols: 3,
            store_tab: StoreTab::All,
            pick_idx: 0,
            pick_scroll_from: 0.0,
            pick_scroll_t: 1.0,
            search_scope: SearchScope::All,
            search_letter_idx: 0,
            search_results,
            search_cursor: 0,
            tools_cursor: 0,
            settings_cursor: 0,
            grid_cols: 3,
            volumes: Vec::new(),
            vol_idx: 0,
            fs_path: Vec::new(),
            fs_entries: Vec::new(),
            fs_cursor: 0,
            fs_error: None,
            saves: Vec::new(),
            saves_cursor: 0,
            saves_error: None,
            storage: None,
            storage_cursor: 0,
            storage_error: None,
            downloads_cursor: 0,
            about_tab: 0,
            about_qr_github: false,
            qr_website: QrMatrix::encode(BANANA_WEBSITE),
            qr_github: QrMatrix::encode(BANANA_GITHUB),
            elapsed: 0.0,
            transition_t: 1.0,
            toast: None,
            pending_cues: vec![Cue::Ready],
        }
    }

    pub fn lang(&self) -> Lang {
        Lang::resolve(self.saved.lang, &self.host.hello().profile.language)
    }

    pub fn palette(&self) -> Palette {
        Palette::build(self.saved.theme, self.saved.accent)
    }

    pub fn sounds_enabled(&self) -> bool {
        self.saved
            .sounds
            .is_enabled(self.host.hello().profile.ui_sounds)
    }

    pub fn swap_ab(&self) -> bool {
        self.host.hello().profile.swap_ab
    }

    pub fn now_unix() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }

    pub fn save_if_enabled(&self) {
        if self.persist_state {
            self.saved.save();
        }
    }

    pub fn current_shelf(&self) -> Option<&Shelf> {
        self.shelves.get(self.shelf_idx)
    }

    pub fn current_lib_app(&self) -> Option<(usize, &AppInfo)> {
        let shelf = self.current_shelf()?;
        let &app_idx = shelf.app_indices.get(self.lib_idx)?;
        Some((app_idx, &self.apps[app_idx]))
    }

    pub fn shelf_scroll_pos(&self) -> f32 {
        let t = ease_out_cubic(self.shelf_scroll_t);
        self.shelf_scroll_from + (self.shelf_idx as f32 - self.shelf_scroll_from) * t
    }

    pub fn lib_scroll_pos(&self) -> f32 {
        let t = ease_out_cubic(self.lib_scroll_t);
        self.lib_scroll_from + (self.lib_idx as f32 - self.lib_scroll_from) * t
    }

    pub fn pick_scroll_pos(&self) -> f32 {
        let t = ease_out_cubic(self.pick_scroll_t);
        self.pick_scroll_from + (self.pick_idx as f32 - self.pick_scroll_from) * t
    }

    pub fn tick(&mut self, dt: f32) {
        self.elapsed += dt;
        self.transition_t = (self.transition_t + dt * 8.5).min(1.0);
        self.shelf_scroll_t = (self.shelf_scroll_t + dt * 7.5).min(1.0);
        self.lib_scroll_t = (self.lib_scroll_t + dt * 7.5).min(1.0);
        self.pick_scroll_t = (self.pick_scroll_t + dt * 7.5).min(1.0);
        if let Some(toast) = &mut self.toast {
            toast.ttl -= dt;
            if toast.ttl <= 0.0 {
                self.toast = None;
            }
        }
        for ev in self.host.events() {
            match ev {
                HostEvent::StatusChanged(v) => self.status.apply_partial(&v, false),
                HostEvent::DownloadsChanged(jobs) => self.downloads = jobs,
                HostEvent::NowPlayingChanged(np) => self.status.now_playing = np,
                HostEvent::SessionHandoff { .. } | HostEvent::Closed => {
                    self.save_if_enabled();
                    self.should_exit = true;
                }
            }
        }
    }

    pub fn set_store_picks(&mut self, picks: Vec<StorePick>) {
        self.store_picks = picks;
        self.store_loaded = true;
        let filtered_len = self.filtered_store_picks().len();
        if self.pick_idx >= filtered_len {
            self.pick_idx = 0;
            self.pick_scroll_from = 0.0;
            self.pick_scroll_t = 1.0;
        }
    }

    pub fn apply_store_updates(&mut self, update_ids: &BTreeSet<String>) {
        let mut changed = false;
        for app in &mut self.apps {
            let has = update_ids.contains(&app.id);
            if app.has_update != has {
                app.has_update = has;
                changed = true;
            }
        }
        if changed {
            self.rebuild_shelves_preserving_focus();
        }
    }

    pub fn apply_store_icon_cached(&mut self, id: &str, path: String) {
        for pick in &mut self.store_picks {
            if pick.id == id {
                pick.cached_icon_path = Some(path.clone());
            }
        }
    }

    pub fn apply_store_action_update(&mut self, upd: StoreActionUpdate) {
        match upd {
            StoreActionUpdate::Progress { label, detail } => {
                let text = format!("{label}: {detail}");
                self.store_status_text = Some(text.clone());
                self.toast = Some(Toast {
                    text,
                    is_error: false,
                    ttl: 6.0,
                });
            }
            StoreActionUpdate::Done(res) => {
                self.store_status_text = None;
                self.apply_store_action_result(res);
            }
        }
    }

    pub fn apply_store_action_result(&mut self, res: StoreActionResult) {
        self.store_busy = false;
        match res {
            StoreActionResult::Installed { label } => {
                if let Ok(mut list) = self.host.apps_refresh(true, false) {
                    for app in &mut list {
                        if let Some(&ts) = self.saved.local_last_played.get(&app.id) {
                            app.last_played_at =
                                Some(app.last_played_at.map_or(ts, |prev| prev.max(ts)));
                        }
                    }
                    self.apps = list;
                    self.rebuild_shelves_preserving_focus();
                }
                let msg = match self.lang() {
                    Lang::En => format!("Installed {label}"),
                    Lang::ZhCn => format!("已安装并刷新：{label}"),
                };
                self.toast(msg, false);
                self.pending_cues.push(Cue::Fav);
            }
            StoreActionResult::Deferred { label } => {
                let msg = match self.lang() {
                    Lang::En => format!("Confirm {label} install in System Home"),
                    Lang::ZhCn => format!("已提交 {label}，请在系统主页弹窗确认"),
                };
                self.toast(msg, false);
                self.pending_cues.push(Cue::Notify);
            }
            StoreActionResult::Failed { message } => {
                self.toast(message, true);
            }
        }
    }

    pub fn is_pick_installed(&self, pick: &StorePick) -> Option<&AppInfo> {
        self.apps.iter().find(|a| a.id == pick.id)
    }

    pub fn filtered_store_picks(&self) -> Vec<usize> {
        self.store_picks
            .iter()
            .enumerate()
            .filter(|(_, p)| match self.store_tab {
                StoreTab::All => true,
                StoreTab::Games => p.is_game(),
                StoreTab::Apps => !p.is_game(),
                StoreTab::Updates => self.apps.iter().any(|a| a.id == p.id && a.has_update),
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn current_store_pick(&self) -> Option<&StorePick> {
        let list = self.filtered_store_picks();
        let &idx = list.get(self.pick_idx)?;
        self.store_picks.get(idx)
    }

    pub fn toast(&mut self, text: impl Into<String>, is_error: bool) {
        self.toast = Some(Toast {
            text: text.into(),
            is_error,
            ttl: 3.2,
        });
        if is_error {
            self.pending_cues.push(Cue::Notify);
        }
    }

    pub fn tool_card_unlocked(&self, idx: usize) -> bool {
        match idx {
            0 => self.host.can("fs.external"),
            1 => self.host.can("saves.manage"),
            2 => self.host.can("packages.manage"),
            3 | 4 => !self.host.is_secondary() && self.host.can("status.read"),
            _ => self.host.can("system.open"),
        }
    }

    pub fn unlocked_tools_count(&self) -> usize {
        (0..6).filter(|&i| self.tool_card_unlocked(i)).count()
    }

    pub fn quick_items(&self) -> Vec<QuickItem> {
        if self.host.is_unconnected() {
            return vec![
                QuickItem::Theme,
                QuickItem::Accent,
                QuickItem::Language,
                QuickItem::Sounds,
                QuickItem::MenuMusic,
                QuickItem::AboutBanana,
                QuickItem::SystemHome,
            ];
        }
        if self.host.is_secondary() {
            let mut items = vec![
                QuickItem::LibraryView,
                QuickItem::SortMode,
                QuickItem::Theme,
                QuickItem::Accent,
                QuickItem::Language,
                QuickItem::Sounds,
                QuickItem::MenuMusic,
            ];
            if !self.saved.hidden.is_empty() {
                items.push(QuickItem::HiddenApps);
            }
            items.push(QuickItem::OpenStore);
            items.push(QuickItem::HomeSetupGuide);
            items.push(QuickItem::AboutBanana);
            items.push(QuickItem::SystemHome);
            return items;
        }
        let kids = self.host.kids_mode();
        let mut items = vec![
            QuickItem::Volume,
            QuickItem::Brightness,
            QuickItem::LibraryView,
            QuickItem::SortMode,
            QuickItem::Theme,
            QuickItem::Accent,
            QuickItem::Language,
            QuickItem::Sounds,
            QuickItem::MenuMusic,
        ];
        if !self.saved.hidden.is_empty() {
            items.push(QuickItem::HiddenApps);
        }
        if !kids {
            items.push(QuickItem::OpenStore);
            items.push(QuickItem::SettingsGrid);
            items.push(QuickItem::DeviceTools);
        }
        items.push(QuickItem::Profiles);
        if !kids {
            items.push(QuickItem::Sleep);
        }
        items.push(QuickItem::PowerMenu);
        items.push(QuickItem::SystemHome);
        items.push(QuickItem::AboutBanana);
        items
    }

    pub fn app_options(&self, app_idx: usize) -> Vec<AppOption> {
        let Some(app) = self.apps.get(app_idx) else {
            return Vec::new();
        };
        let kids = self.host.kids_mode();
        let mut opts = vec![AppOption::LaunchOrResume];
        if !app.is_service() {
            opts.push(AppOption::ToggleFavorite);
            opts.push(AppOption::TogglePin);
            opts.push(AppOption::ToggleHide);
        }
        if !kids {
            if !self.host.is_secondary() {
                opts.push(AppOption::SystemDetail);
            }
            if app.has_update {
                opts.push(AppOption::CheckUpdates);
            }
            if !app.is_service() && !self.host.is_secondary() {
                opts.push(AppOption::ExportSaves);
                opts.push(AppOption::ClearSaves);
                opts.push(AppOption::Uninstall);
            }
        }
        opts
    }

    fn rebuild_shelves_preserving_focus(&mut self) {
        let current_key = self
            .shelves
            .get(self.shelf_idx)
            .map(|s| s.key.clone())
            .unwrap_or_else(|| "all".into());
        let current_app = self.current_lib_app().map(|(_, a)| a.id.clone());
        let lang = self.lang();
        self.shelves = build_shelves(&self.apps, &self.saved, lang, self.host.kids_mode());
        self.shelf_idx = self
            .shelves
            .iter()
            .position(|s| s.key == current_key)
            .or_else(|| {
                self.shelves
                    .iter()
                    .position(|s| s.kind == ShelfKind::AllApps)
            })
            .unwrap_or(0);
        self.shelf_scroll_from = self.shelf_idx as f32;
        self.shelf_scroll_t = 1.0;
        if let Some(shelf) = self.shelves.get(self.shelf_idx) {
            if let Some(id) = current_app
                && let Some(pos) = shelf
                    .app_indices
                    .iter()
                    .position(|&i| self.apps[i].id == id)
            {
                self.lib_idx = pos;
            } else if shelf.app_indices.is_empty() {
                self.lib_idx = 0;
            } else if self.lib_idx >= shelf.app_indices.len() {
                self.lib_idx = shelf.app_indices.len() - 1;
            }
        }
        self.lib_scroll_from = self.lib_idx as f32;
        self.lib_scroll_t = 1.0;
        self.refresh_search();
    }

    fn refresh_search(&mut self) {
        let letter = SEARCH_LETTERS
            .get(self.search_letter_idx)
            .copied()
            .flatten();
        self.search_results = filter_apps(&self.apps, &self.saved, self.search_scope, "", letter);
        if self.search_cursor >= self.search_results.len() {
            self.search_cursor = self.search_results.len().saturating_sub(1);
        }
    }

    fn move_shelf(&mut self, delta: isize) {
        if self.shelves.is_empty() {
            return;
        }
        let len = self.shelves.len() as isize;
        let next = (self.shelf_idx as isize + delta).rem_euclid(len) as usize;
        if next != self.shelf_idx {
            self.shelf_scroll_from = self.shelf_scroll_pos();
            self.shelf_idx = next;
            self.shelf_scroll_t = 0.0;
            self.saved.last_shelf = self.shelves[next].key.clone();
            self.pending_cues.push(Cue::Scroll);
        }
    }

    fn move_lib(&mut self, delta: isize) {
        let len = self.current_shelf().map_or(0, |s| s.app_indices.len()) as isize;
        if len <= 1 {
            return;
        }
        let next = (self.lib_idx as isize + delta).rem_euclid(len) as usize;
        if next != self.lib_idx {
            self.lib_scroll_from = self.lib_scroll_pos();
            self.lib_idx = next;
            self.lib_scroll_t = 0.0;
            self.pending_cues.push(Cue::Scroll);
        }
    }

    fn move_pick(&mut self, delta: isize) {
        let len = self.filtered_store_picks().len() as isize;
        if len <= 1 {
            return;
        }
        let next = (self.pick_idx as isize + delta).rem_euclid(len) as usize;
        if next != self.pick_idx {
            self.pick_scroll_from = self.pick_scroll_pos();
            self.pick_idx = next;
            self.pick_scroll_t = 0.0;
            self.pending_cues.push(Cue::Scroll);
        }
    }

    /// Processes one logical button press.
    ///
    /// Note: `gizlet-device-input` already applies `GIZLET_SWAP_AB` and
    /// `GIZLET_INPUT_CONFIG`, so we intentionally do NOT swap A/B again here.
    pub fn on_button(&mut self, btn: Button) {
        let prev_screen = self.screen;
        // Modals capture all input first.
        match self.modal.clone() {
            Modal::Welcome => {
                self.on_welcome_button(btn);
                if self.screen != prev_screen {
                    self.transition_t = 0.0;
                }
                return;
            }
            Modal::QuickMenu { cursor } => {
                self.on_quick_menu_button(btn, cursor);
                if self.screen != prev_screen {
                    self.transition_t = 0.0;
                }
                return;
            }
            Modal::AppOptions { app_idx, cursor } => {
                self.on_app_options_button(btn, app_idx, cursor);
                if self.screen != prev_screen {
                    self.transition_t = 0.0;
                }
                return;
            }
            Modal::None => {}
        }

        // Global START opens Quick Menu from any screen.
        if btn == Button::Start {
            self.modal = Modal::QuickMenu { cursor: 0 };
            self.pending_cues.push(Cue::Select);
            return;
        }

        match self.screen {
            Screen::SetupGuide => self.on_setup_guide_button(btn),
            Screen::Home => self.on_home_button(btn),
            Screen::Library => self.on_library_button(btn),
            Screen::StorePicks => self.on_store_picks_button(btn),
            Screen::Search => self.on_search_button(btn),
            Screen::Tools => self.on_tools_button(btn),
            Screen::Files => self.on_files_button(btn),
            Screen::Saves => self.on_saves_button(btn),
            Screen::Storage => self.on_storage_button(btn),
            Screen::Downloads => self.on_downloads_button(btn),
            Screen::NowPlaying => self.on_now_playing_button(btn),
            Screen::SettingsGrid => self.on_settings_grid_button(btn),
            Screen::AboutBanana => self.on_about_button(btn),
        }
        if self.screen != prev_screen {
            self.transition_t = 0.0;
        }
    }

    fn on_setup_guide_button(&mut self, btn: Button) {
        match btn {
            Button::A | Button::B => {
                if self.host.is_unconnected() {
                    self.save_if_enabled();
                    self.exit_code = 0;
                    self.should_exit = true;
                } else {
                    self.screen = Screen::Home;
                }
                self.pending_cues.push(Cue::Back);
            }
            Button::Y => {
                self.saved.theme = self.saved.theme.toggle();
                self.save_if_enabled();
                let msg = match (self.saved.theme, self.lang()) {
                    (crate::theme::ThemeMode::Dark, Lang::En) => "Theme saved: Banana Dark",
                    (crate::theme::ThemeMode::Light, Lang::En) => "Theme saved: Banana Light",
                    (crate::theme::ThemeMode::Dark, Lang::ZhCn) => "已保存主题：香蕉暗色",
                    (crate::theme::ThemeMode::Light, Lang::ZhCn) => "已保存主题：香蕉浅色",
                };
                self.toast(msg, false);
                self.pending_cues.push(Cue::Select);
            }
            Button::Left | Button::L1 => {
                self.saved.accent = self.saved.accent.prev();
                self.save_if_enabled();
                let msg = match self.lang() {
                    Lang::En => format!("Accent saved: {:?}", self.saved.accent),
                    Lang::ZhCn => format!("已保存强调色：{:?}", self.saved.accent),
                };
                self.toast(msg, false);
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Right | Button::R1 => {
                self.saved.accent = self.saved.accent.next();
                self.save_if_enabled();
                let msg = match self.lang() {
                    Lang::En => format!("Accent saved: {:?}", self.saved.accent),
                    Lang::ZhCn => format!("已保存强调色：{:?}", self.saved.accent),
                };
                self.toast(msg, false);
                self.pending_cues.push(Cue::Scroll);
            }
            Button::X => {
                self.about_tab = 0;
                self.screen = Screen::AboutBanana;
                self.pending_cues.push(Cue::Select);
            }
            _ => {}
        }
    }

    fn on_welcome_button(&mut self, btn: Button) {
        match btn {
            Button::A | Button::B | Button::Start => {
                self.saved.seen_welcome = true;
                self.save_if_enabled();
                self.modal = Modal::None;
                self.pending_cues.push(Cue::Select);
            }
            Button::X => {
                self.saved.seen_welcome = true;
                self.save_if_enabled();
                self.modal = Modal::None;
                self.about_tab = 0;
                self.screen = Screen::AboutBanana;
                self.pending_cues.push(Cue::Select);
            }
            Button::Y => {
                self.about_qr_github = !self.about_qr_github;
                self.pending_cues.push(Cue::Scroll);
            }
            _ => {}
        }
    }

    fn on_home_button(&mut self, btn: Button) {
        match btn {
            Button::Left | Button::L1 => self.move_shelf(-1),
            Button::Right | Button::R1 => self.move_shelf(1),
            Button::A => self.enter_selected_shelf(),
            Button::Select => {
                self.search_letter_idx = 0;
                self.search_cursor = 0;
                self.refresh_search();
                self.screen = Screen::Search;
                self.pending_cues.push(Cue::Select);
            }
            Button::Y => {
                // Quick Dark / Light pixel theme switch right from home!
                self.saved.theme = self.saved.theme.toggle();
                self.save_if_enabled();
                let msg = match (self.saved.theme, self.lang()) {
                    (crate::theme::ThemeMode::Dark, Lang::En) => "Theme: Banana Dark",
                    (crate::theme::ThemeMode::Light, Lang::En) => "Theme: Banana Light",
                    (crate::theme::ThemeMode::Dark, Lang::ZhCn) => "主题：香蕉暗色",
                    (crate::theme::ThemeMode::Light, Lang::ZhCn) => "主题：香蕉浅色",
                };
                self.toast(msg, false);
                self.pending_cues.push(Cue::Select);
            }
            Button::X => {
                // Resume Now Playing if active, otherwise launch the shelf's last played app.
                if let Some(np) = self.status.now_playing.clone() {
                    if self.host.kids_mode() {
                        return;
                    }
                    if np.background {
                        self.resume_app(&np.id);
                    } else {
                        self.screen = Screen::NowPlaying;
                        self.pending_cues.push(Cue::Select);
                    }
                } else if let Some(shelf) = self.current_shelf()
                    && let Some(&first_idx) = shelf.app_indices.first()
                {
                    let id = self.apps[first_idx].id.clone();
                    if self.apps[first_idx].is_service() {
                        self.open_system(&format!("service_detail/{id}"));
                    } else {
                        self.launch_app(&id);
                    }
                }
            }
            Button::B => {
                // In Preview, Secondary, or normal App mode (not active home launcher), B exits
                // cleanly back to the built-in Launcher so the user is never trapped.
                if matches!(
                    self.host.mode(),
                    RunMode::Preview | RunMode::App | RunMode::Secondary
                ) {
                    self.save_if_enabled();
                    self.exit_code = 0;
                    self.should_exit = true;
                    self.pending_cues.push(Cue::Back);
                }
            }
            _ => {}
        }
    }

    fn enter_selected_shelf(&mut self) {
        let Some(shelf) = self.current_shelf().cloned() else {
            return;
        };
        self.saved.last_shelf = shelf.key.clone();
        self.pending_cues.push(Cue::Select);
        match shelf.kind {
            ShelfKind::StorePicks => {
                self.screen = Screen::StorePicks;
            }
            ShelfKind::Tools => {
                self.screen = Screen::Tools;
            }
            ShelfKind::AboutBanana => {
                self.about_tab = 0;
                self.screen = Screen::AboutBanana;
            }
            _ => {
                self.lib_idx = 0;
                self.lib_scroll_from = 0.0;
                self.lib_scroll_t = 1.0;
                self.screen = Screen::Library;
            }
        }
    }

    fn on_library_button(&mut self, btn: Button) {
        let cols = self.lib_grid_cols.clamp(2, 4) as isize;
        let in_grid = self.saved.library_view == LibraryView::Grid;
        match btn {
            Button::Left => self.move_lib(-1),
            Button::Right => self.move_lib(1),
            Button::Up if in_grid => self.move_lib(-cols),
            Button::Down if in_grid => self.move_lib(cols),
            Button::L1 => self.move_lib(if in_grid { -(cols * 2) } else { -1 }),
            Button::R1 => self.move_lib(if in_grid { cols * 2 } else { 1 }),
            Button::L2 => {
                self.saved.library_view = self.saved.library_view.toggle();
                self.save_if_enabled();
                let msg = match self.lang() {
                    Lang::En => format!("View: {}", self.saved.library_view.label(Lang::En)),
                    Lang::ZhCn => {
                        format!("视图模式：{}", self.saved.library_view.label(Lang::ZhCn))
                    }
                };
                self.toast(msg, false);
                self.pending_cues.push(Cue::Select);
            }
            Button::R2 => {
                self.saved.sort_mode = self.saved.sort_mode.next();
                self.save_if_enabled();
                self.rebuild_shelves_preserving_focus();
                let msg = match self.lang() {
                    Lang::En => format!("Sort: {}", self.saved.sort_mode.label(Lang::En)),
                    Lang::ZhCn => format!("排序方式：{}", self.saved.sort_mode.label(Lang::ZhCn)),
                };
                self.toast(msg, false);
                self.pending_cues.push(Cue::Scroll);
            }
            Button::B => {
                self.screen = Screen::Home;
                self.pending_cues.push(Cue::Back);
            }
            Button::A => {
                if let Some((_, app)) = self.current_lib_app() {
                    let id = app.id.clone();
                    let is_service = app.is_service();
                    let is_bg_running = self
                        .status
                        .now_playing
                        .as_ref()
                        .is_some_and(|np| np.id == id && np.background);
                    if is_service {
                        self.open_system(&format!("service_detail/{id}"));
                    } else if is_bg_running {
                        self.resume_app(&id);
                    } else {
                        self.launch_app(&id);
                    }
                }
            }
            Button::Y => {
                if let Some((_, app)) = self.current_lib_app()
                    && !app.is_service()
                {
                    let id = app.id.clone();
                    let added = self.saved.toggle_favorite(&id);
                    self.save_if_enabled();
                    self.rebuild_shelves_preserving_focus();
                    let msg = if added {
                        self.lang().t("Added to Favorites", "已加入收藏夹")
                    } else {
                        self.lang().t("Removed from Favorites", "已移出收藏夹")
                    };
                    self.toast(msg, false);
                    self.pending_cues.push(Cue::Fav);
                }
            }
            Button::X => {
                if let Some((app_idx, _)) = self.current_lib_app() {
                    self.modal = Modal::AppOptions { app_idx, cursor: 0 };
                    self.pending_cues.push(Cue::Select);
                }
            }
            Button::Select => {
                self.search_letter_idx = 0;
                self.search_cursor = 0;
                self.refresh_search();
                self.screen = Screen::Search;
                self.pending_cues.push(Cue::Select);
            }
            _ => {}
        }
    }

    fn on_store_picks_button(&mut self, btn: Button) {
        match btn {
            Button::Left | Button::L1 => self.move_pick(-1),
            Button::Right | Button::R1 => self.move_pick(1),
            Button::Up | Button::L2 => {
                self.store_tab = self.store_tab.prev();
                self.pick_idx = 0;
                self.pick_scroll_from = 0.0;
                self.pick_scroll_t = 1.0;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Down | Button::R2 => {
                self.store_tab = self.store_tab.next();
                self.pick_idx = 0;
                self.pick_scroll_from = 0.0;
                self.pick_scroll_t = 1.0;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::B => {
                self.screen = Screen::Home;
                self.pending_cues.push(Cue::Back);
            }
            Button::A => {
                if let Some(pick) = self.current_store_pick().cloned() {
                    let installed = self.is_pick_installed(&pick).cloned();
                    if self.host.can("system.open") {
                        let target = format!("store/detail/{}", pick.repo);
                        self.open_system(&target);
                    } else if self.host.is_secondary() {
                        if let Some(ref app) = installed
                            && !app.has_update
                        {
                            self.launch_app(&app.id);
                        } else if self.store_busy {
                            self.toast(
                                self.lang()
                                    .t("Install already in progress...", "正在安装中，请稍候..."),
                                false,
                            );
                        } else {
                            let label = pick.display_name(self.lang()).to_string();
                            let upgrade_id = installed.filter(|a| a.has_update).map(|a| a.id);
                            let msg = match self.lang() {
                                Lang::En => format!("Requesting {}...", label),
                                Lang::ZhCn => format!("正在请求安装/更新 {}...", label),
                            };
                            self.toast(msg, false);
                            self.store_busy = true;
                            self.pending_store_action = Some((pick.repo, upgrade_id, label));
                            self.pending_cues.push(Cue::Select);
                        }
                    } else {
                        let target = format!("store/detail/{}", pick.repo);
                        self.open_system(&target);
                    }
                } else if self.host.can("system.open") {
                    self.open_system("store");
                }
            }
            Button::X => {
                if self.host.can("system.open") {
                    self.open_system("store");
                } else {
                    self.store_tab = self.store_tab.next();
                    self.pick_idx = 0;
                    self.pick_scroll_from = 0.0;
                    self.pick_scroll_t = 1.0;
                    self.pending_cues.push(Cue::Scroll);
                }
            }
            Button::Y => {
                if self.host.can("system.open") {
                    self.open_system("store/updates");
                } else {
                    self.store_tab = StoreTab::Updates;
                    self.pick_idx = 0;
                    self.pick_scroll_from = 0.0;
                    self.pick_scroll_t = 1.0;
                    self.pending_cues.push(Cue::Scroll);
                }
            }
            Button::Select => {
                if self.host.can("system.open") {
                    self.open_system("store/search");
                } else {
                    self.screen = Screen::Search;
                    self.refresh_search();
                    self.pending_cues.push(Cue::Select);
                }
            }
            _ => {}
        }
    }

    fn on_search_button(&mut self, btn: Button) {
        match btn {
            Button::L2 => {
                self.search_scope = self.search_scope.prev();
                self.search_cursor = 0;
                self.refresh_search();
                self.pending_cues.push(Cue::Scroll);
            }
            Button::R2 => {
                self.search_scope = self.search_scope.next();
                self.search_cursor = 0;
                self.refresh_search();
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Left | Button::L1 => {
                let len = SEARCH_LETTERS.len();
                self.search_letter_idx = (self.search_letter_idx + len - 1) % len;
                self.search_cursor = 0;
                self.refresh_search();
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Right | Button::R1 => {
                self.search_letter_idx = (self.search_letter_idx + 1) % SEARCH_LETTERS.len();
                self.search_cursor = 0;
                self.refresh_search();
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Up => {
                if !self.search_results.is_empty() {
                    let len = self.search_results.len();
                    self.search_cursor = (self.search_cursor + len - 1) % len;
                    self.pending_cues.push(Cue::Scroll);
                }
            }
            Button::Down => {
                if !self.search_results.is_empty() {
                    self.search_cursor = (self.search_cursor + 1) % self.search_results.len();
                    self.pending_cues.push(Cue::Scroll);
                }
            }
            Button::A => {
                if let Some(&idx) = self.search_results.get(self.search_cursor) {
                    let id = self.apps[idx].id.clone();
                    self.launch_app(&id);
                }
            }
            Button::Y => {
                if let Some(&idx) = self.search_results.get(self.search_cursor) {
                    let id = self.apps[idx].id.clone();
                    let added = self.saved.toggle_favorite(&id);
                    self.save_if_enabled();
                    self.rebuild_shelves_preserving_focus();
                    let msg = if added {
                        self.lang().t("Added to Favorites", "已加入收藏夹")
                    } else {
                        self.lang().t("Removed from Favorites", "已移出收藏夹")
                    };
                    self.toast(msg, false);
                    self.pending_cues.push(Cue::Fav);
                }
            }
            Button::X => {
                if let Some(&app_idx) = self.search_results.get(self.search_cursor) {
                    self.modal = Modal::AppOptions { app_idx, cursor: 0 };
                    self.pending_cues.push(Cue::Select);
                }
            }
            Button::B => {
                self.screen = Screen::Home;
                self.pending_cues.push(Cue::Back);
            }
            _ => {}
        }
    }

    fn on_tools_button(&mut self, btn: Button) {
        const COUNT: usize = 6;
        let cols = self.grid_cols.clamp(2, 3);
        match btn {
            Button::Left => {
                self.tools_cursor = (self.tools_cursor + COUNT - 1) % COUNT;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Right => {
                self.tools_cursor = (self.tools_cursor + 1) % COUNT;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Up => {
                self.tools_cursor = (self.tools_cursor + COUNT - cols) % COUNT;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Down => {
                self.tools_cursor = (self.tools_cursor + cols) % COUNT;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::B => {
                self.screen = Screen::Home;
                self.pending_cues.push(Cue::Back);
            }
            Button::Y => {
                if self.host.is_secondary() || self.unlocked_tools_count() < 6 {
                    self.screen = Screen::SetupGuide;
                    self.pending_cues.push(Cue::Select);
                }
            }
            Button::A => {
                if self.host.is_secondary() && !self.tool_card_unlocked(self.tools_cursor) {
                    let msg = self.lang().t(
                        "Set as Home Launcher to unlock (press Y for guide)",
                        "需设为主屏启动器后解锁（按 Y 查看 3 步引导）",
                    );
                    self.toast(msg, false);
                    self.pending_cues.push(Cue::Notify);
                    return;
                }
                self.pending_cues.push(Cue::Select);
                match self.tools_cursor {
                    0 => self.open_files_screen(),
                    1 => self.open_saves_screen(),
                    2 => self.open_storage_screen(),
                    3 => {
                        self.downloads = self.host.downloads_list().unwrap_or_default();
                        self.downloads_cursor = 0;
                        self.screen = Screen::Downloads;
                    }
                    4 => self.screen = Screen::NowPlaying,
                    _ => self.screen = Screen::SettingsGrid,
                }
            }
            _ => {}
        }
    }

    fn open_files_screen(&mut self) {
        self.fs_error = None;
        self.fs_path.clear();
        self.fs_cursor = 0;
        match self.host.fs_volumes() {
            Ok(vols) => {
                self.volumes = vols;
                self.vol_idx = 0;
                self.reload_fs_dir();
            }
            Err(err) => {
                self.volumes.clear();
                self.fs_entries.clear();
                self.fs_error = Some(self.format_host_error(&err));
            }
        }
        self.screen = Screen::Files;
    }

    fn reload_fs_dir(&mut self) {
        self.fs_error = None;
        let Some(vol) = self.volumes.get(self.vol_idx) else {
            self.fs_entries.clear();
            return;
        };
        let rel = self.fs_path.join("/");
        match self.host.fs_ls(&vol.id.clone(), &rel) {
            Ok(entries) => {
                self.fs_entries = entries;
                if self.fs_cursor >= self.fs_entries.len() {
                    self.fs_cursor = self.fs_entries.len().saturating_sub(1);
                }
            }
            Err(err) => {
                self.fs_entries.clear();
                self.fs_error = Some(self.format_host_error(&err));
            }
        }
    }

    fn on_files_button(&mut self, btn: Button) {
        match btn {
            Button::Up => {
                if !self.fs_entries.is_empty() {
                    let len = self.fs_entries.len();
                    self.fs_cursor = (self.fs_cursor + len - 1) % len;
                    self.pending_cues.push(Cue::Scroll);
                }
            }
            Button::Down => {
                if !self.fs_entries.is_empty() {
                    self.fs_cursor = (self.fs_cursor + 1) % self.fs_entries.len();
                    self.pending_cues.push(Cue::Scroll);
                }
            }
            Button::L1 | Button::R1 => {
                if self.volumes.len() > 1 {
                    self.vol_idx = (self.vol_idx + 1) % self.volumes.len();
                    self.fs_path.clear();
                    self.fs_cursor = 0;
                    self.reload_fs_dir();
                    self.pending_cues.push(Cue::Scroll);
                }
            }
            Button::A => {
                if let Some(entry) = self.fs_entries.get(self.fs_cursor).cloned() {
                    if entry.kind == "dir" {
                        self.fs_path.push(entry.name);
                        self.fs_cursor = 0;
                        self.reload_fs_dir();
                        self.pending_cues.push(Cue::Select);
                    } else if entry.name.to_ascii_lowercase().ends_with(".gzl") {
                        self.install_selected_gzl(&entry.name);
                    }
                }
            }
            Button::X => {
                if let Some(entry) = self.fs_entries.get(self.fs_cursor).cloned() {
                    if entry.name.to_ascii_lowercase().ends_with(".gzl") {
                        self.install_selected_gzl(&entry.name);
                    } else if let Some(vol) = self.volumes.get(self.vol_idx).cloned() {
                        let rel = self.join_fs_path(&entry.name);
                        match self.host.fs_rm(&vol.id, &rel, entry.kind == "dir") {
                            Ok(()) => {
                                let msg = match self.lang() {
                                    Lang::En => format!("Removed {}", entry.name),
                                    Lang::ZhCn => format!("已删除 {}", entry.name),
                                };
                                self.toast(msg, false);
                                self.reload_fs_dir();
                            }
                            Err(err) => self.toast(self.format_host_error(&err), true),
                        }
                    }
                }
            }
            Button::Y => {
                if let Some(vol) = self.volumes.get(self.vol_idx).cloned() {
                    let name = format!("folder-{}", Self::now_unix() % 10_000);
                    let rel = self.join_fs_path(&name);
                    match self.host.fs_mkdir(&vol.id, &rel) {
                        Ok(()) => {
                            let msg = match self.lang() {
                                Lang::En => format!("Created {name}"),
                                Lang::ZhCn => format!("已新建目录 {name}"),
                            };
                            self.toast(msg, false);
                            self.reload_fs_dir();
                        }
                        Err(err) => self.toast(self.format_host_error(&err), true),
                    }
                }
            }
            Button::B => {
                if self.fs_path.pop().is_some() {
                    self.fs_cursor = 0;
                    self.reload_fs_dir();
                    self.pending_cues.push(Cue::Back);
                } else {
                    self.screen = Screen::Tools;
                    self.pending_cues.push(Cue::Back);
                }
            }
            _ => {}
        }
    }

    fn join_fs_path(&self, name: &str) -> String {
        if self.fs_path.is_empty() {
            name.to_string()
        } else {
            format!("{}/{}", self.fs_path.join("/"), name)
        }
    }

    fn install_selected_gzl(&mut self, name: &str) {
        let Some(vol) = self.volumes.get(self.vol_idx).cloned() else {
            return;
        };
        let rel = self.join_fs_path(name);
        match self
            .host
            .packages_install_local("external", Some(&vol.id), &rel)
        {
            Ok(res) => {
                let id = res["id"].as_str().unwrap_or(name);
                let msg = match self.lang() {
                    Lang::En => format!("Installed {id}"),
                    Lang::ZhCn => format!("已安装 {id}"),
                };
                self.toast(msg, false);
                if let Ok(list) = self.host.apps_list(true, false) {
                    self.apps = list;
                    self.rebuild_shelves_preserving_focus();
                }
            }
            Err(err) => self.toast(self.format_host_error(&err), true),
        }
    }

    fn open_saves_screen(&mut self) {
        self.saves_error = None;
        self.saves_cursor = 0;
        match self.host.saves_list() {
            Ok(list) => self.saves = list,
            Err(err) => {
                self.saves.clear();
                self.saves_error = Some(self.format_host_error(&err));
            }
        }
        self.screen = Screen::Saves;
    }

    fn on_saves_button(&mut self, btn: Button) {
        match btn {
            Button::Up => {
                if !self.saves.is_empty() {
                    let len = self.saves.len();
                    self.saves_cursor = (self.saves_cursor + len - 1) % len;
                    self.pending_cues.push(Cue::Scroll);
                }
            }
            Button::Down => {
                if !self.saves.is_empty() {
                    self.saves_cursor = (self.saves_cursor + 1) % self.saves.len();
                    self.pending_cues.push(Cue::Scroll);
                }
            }
            Button::A => {
                if let Some(save) = self.saves.get(self.saves_cursor).cloned() {
                    let dest = format!("backups/{}.zip", save.app_id);
                    match self.host.saves_export(&save.app_id, &dest) {
                        Ok(_) => {
                            let msg = match self.lang() {
                                Lang::En => format!("Exported to /home/{dest}"),
                                Lang::ZhCn => format!("已导出至 /home/{dest}"),
                            };
                            self.toast(msg, false);
                            self.pending_cues.push(Cue::Select);
                        }
                        Err(err) => self.toast(self.format_host_error(&err), true),
                    }
                }
            }
            Button::X => {
                if let Some(save) = self.saves.get(self.saves_cursor).cloned() {
                    let src = format!("backups/{}.zip", save.app_id);
                    match self.host.saves_import(&save.app_id, &src) {
                        Ok(_) => {
                            let msg = match self.lang() {
                                Lang::En => format!("Restored {}", save.name),
                                Lang::ZhCn => format!("已恢复 {} 存档", save.name),
                            };
                            self.toast(msg, false);
                            self.open_saves_screen();
                        }
                        Err(err) => self.toast(self.format_host_error(&err), true),
                    }
                }
            }
            Button::Y => {
                if let Some(save) = self.saves.get(self.saves_cursor).cloned() {
                    match self.host.saves_clear(&save.app_id) {
                        Ok(cleared) => {
                            let msg = match self.lang() {
                                Lang::En => format!("Cleared {}", format_bytes(cleared)),
                                Lang::ZhCn => format!("已清空 {}", format_bytes(cleared)),
                            };
                            self.toast(msg, false);
                            self.open_saves_screen();
                        }
                        Err(err) => self.toast(self.format_host_error(&err), true),
                    }
                }
            }
            Button::B => {
                self.screen = Screen::Tools;
                self.pending_cues.push(Cue::Back);
            }
            _ => {}
        }
    }

    fn open_storage_screen(&mut self) {
        self.storage_error = None;
        self.storage_cursor = 0;
        match self.host.packages_storage() {
            Ok(rep) => self.storage = Some(rep),
            Err(err) => {
                self.storage = None;
                self.storage_error = Some(self.format_host_error(&err));
            }
        }
        self.screen = Screen::Storage;
    }

    fn on_storage_button(&mut self, btn: Button) {
        let len = self.storage.as_ref().map_or(0, |s| s.apps.len());
        match btn {
            Button::Up if len > 0 => {
                self.storage_cursor = (self.storage_cursor + len - 1) % len;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Down if len > 0 => {
                self.storage_cursor = (self.storage_cursor + 1) % len;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::X => {
                if let Some(rep) = &self.storage
                    && let Some((id, _)) = rep.apps.get(self.storage_cursor).cloned()
                {
                    match self.host.packages_uninstall(&id) {
                        Ok(_) => {
                            let msg = match self.lang() {
                                Lang::En => format!("Uninstalled {id}"),
                                Lang::ZhCn => format!("已卸载 {id}"),
                            };
                            self.toast(msg, false);
                            if let Ok(list) = self.host.apps_list(true, false) {
                                self.apps = list;
                                self.rebuild_shelves_preserving_focus();
                            }
                            self.open_storage_screen();
                        }
                        Err(err) => self.toast(self.format_host_error(&err), true),
                    }
                }
            }
            Button::Y => self.open_system("settings/storage"),
            Button::B => {
                self.screen = Screen::Tools;
                self.pending_cues.push(Cue::Back);
            }
            _ => {}
        }
    }

    fn on_downloads_button(&mut self, btn: Button) {
        match btn {
            Button::Up if !self.downloads.is_empty() => {
                let len = self.downloads.len();
                self.downloads_cursor = (self.downloads_cursor + len - 1) % len;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Down if !self.downloads.is_empty() => {
                self.downloads_cursor = (self.downloads_cursor + 1) % self.downloads.len();
                self.pending_cues.push(Cue::Scroll);
            }
            Button::X => {
                if let Some(job) = self.downloads.get(self.downloads_cursor).cloned() {
                    match self.host.downloads_cancel(&job.id) {
                        Ok(()) => {
                            let msg = match self.lang() {
                                Lang::En => format!("Cancelled {}", job.name),
                                Lang::ZhCn => format!("已取消 {}", job.name),
                            };
                            self.toast(msg, false);
                            self.downloads = self.host.downloads_list().unwrap_or_default();
                        }
                        Err(err) => self.toast(self.format_host_error(&err), true),
                    }
                }
            }
            Button::Y => self.open_system("store/updates"),
            Button::B => {
                self.screen = Screen::Tools;
                self.pending_cues.push(Cue::Back);
            }
            _ => {}
        }
    }

    fn on_now_playing_button(&mut self, btn: Button) {
        let np = self.status.now_playing.clone();
        match btn {
            Button::A => {
                if let Some(np) = np {
                    let cmd = if np.playing { "pause" } else { "play" };
                    match self.host.media_command(&np.id, cmd) {
                        Ok(()) => {
                            if let Some(cur) = &mut self.status.now_playing {
                                cur.playing = !np.playing;
                            }
                            self.pending_cues.push(Cue::Select);
                        }
                        Err(err) => self.toast(self.format_host_error(&err), true),
                    }
                }
            }
            Button::Left | Button::L1 => {
                if let Some(np) = np {
                    if let Err(err) = self.host.media_command(&np.id, "previous") {
                        self.toast(self.format_host_error(&err), true);
                    } else {
                        self.pending_cues.push(Cue::Scroll);
                    }
                }
            }
            Button::Right | Button::R1 => {
                if let Some(np) = np {
                    if let Err(err) = self.host.media_command(&np.id, "next") {
                        self.toast(self.format_host_error(&err), true);
                    } else {
                        self.pending_cues.push(Cue::Scroll);
                    }
                }
            }
            Button::Up => {
                if let Some(np) = np {
                    let v = (np.music_volume + 5).min(100);
                    match self.host.media_set_volume(&np.id, v) {
                        Ok(applied) => {
                            if let Some(cur) = &mut self.status.now_playing {
                                cur.music_volume = applied;
                            }
                            self.pending_cues.push(Cue::Scroll);
                        }
                        Err(err) => self.toast(self.format_host_error(&err), true),
                    }
                }
            }
            Button::Down => {
                if let Some(np) = np {
                    let v = np.music_volume.saturating_sub(5);
                    match self.host.media_set_volume(&np.id, v) {
                        Ok(applied) => {
                            if let Some(cur) = &mut self.status.now_playing {
                                cur.music_volume = applied;
                            }
                            self.pending_cues.push(Cue::Scroll);
                        }
                        Err(err) => self.toast(self.format_host_error(&err), true),
                    }
                }
            }
            Button::X => {
                if let Some(np) = np {
                    if np.background {
                        self.resume_app(&np.id);
                    } else {
                        self.open_system("now_playing");
                    }
                }
            }
            Button::Y => {
                if let Some(np) = np {
                    if let Err(err) = self.host.media_command(&np.id, "stop") {
                        self.toast(self.format_host_error(&err), true);
                    } else {
                        self.pending_cues.push(Cue::Back);
                    }
                }
            }
            Button::B => {
                self.screen = Screen::Tools;
                self.pending_cues.push(Cue::Back);
            }
            _ => {}
        }
    }

    fn on_settings_grid_button(&mut self, btn: Button) {
        const COUNT: usize = SETTINGS_CARDS.len();
        let cols = self.grid_cols.clamp(2, 3);
        match btn {
            Button::Left => {
                self.settings_cursor = (self.settings_cursor + COUNT - 1) % COUNT;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Right => {
                self.settings_cursor = (self.settings_cursor + 1) % COUNT;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Up => {
                self.settings_cursor = (self.settings_cursor + COUNT - cols) % COUNT;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Down => {
                self.settings_cursor = (self.settings_cursor + cols) % COUNT;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::A => {
                let target = SETTINGS_CARDS[self.settings_cursor].target;
                self.open_system(target);
            }
            Button::X => self.open_system("settings"),
            Button::B => {
                self.screen = Screen::Tools;
                self.pending_cues.push(Cue::Back);
            }
            _ => {}
        }
    }

    fn on_about_button(&mut self, btn: Button) {
        match btn {
            Button::Left | Button::Right | Button::L1 | Button::R1 => {
                self.about_tab = 1 - self.about_tab;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::X | Button::Y => {
                self.about_qr_github = !self.about_qr_github;
                self.pending_cues.push(Cue::Scroll);
            }
            Button::B | Button::A => {
                self.screen = if self.host.is_unconnected() {
                    Screen::SetupGuide
                } else {
                    Screen::Home
                };
                self.pending_cues.push(Cue::Back);
            }
            _ => {}
        }
    }

    fn on_quick_menu_button(&mut self, btn: Button, cursor: usize) {
        let items = self.quick_items();
        let len = items.len();
        let cursor = cursor.min(len.saturating_sub(1));
        match btn {
            Button::Up => {
                let next = (cursor + len - 1) % len;
                self.modal = Modal::QuickMenu { cursor: next };
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Down => {
                let next = (cursor + 1) % len;
                self.modal = Modal::QuickMenu { cursor: next };
                self.pending_cues.push(Cue::Scroll);
            }
            Button::B | Button::Start => {
                self.modal = Modal::None;
                self.pending_cues.push(Cue::Back);
            }
            Button::Left | Button::Right | Button::A | Button::Y => {
                let item = items[cursor];
                let delta: i32 = match btn {
                    Button::Left => -5,
                    Button::Right => 5,
                    _ => 0,
                };
                match item {
                    QuickItem::Volume => {
                        if btn == Button::Y || btn == Button::A {
                            let target = !self.status.muted;
                            match self.host.set_muted(target) {
                                Ok(m) => self.status.muted = m,
                                Err(err) => self.toast(self.format_host_error(&err), true),
                            }
                        } else if delta != 0 {
                            let next = (self.status.volume as i32 + delta).clamp(0, 100) as u8;
                            match self.host.set_volume(next) {
                                Ok(v) => {
                                    self.status.volume = v;
                                    self.status.muted = false;
                                }
                                Err(err) => self.toast(self.format_host_error(&err), true),
                            }
                        }
                        self.pending_cues.push(Cue::Scroll);
                    }
                    QuickItem::Brightness if delta != 0 => {
                        let next = (self.status.brightness as i32 + delta).clamp(5, 100) as u8;
                        match self.host.set_brightness(next) {
                            Ok(v) => self.status.brightness = v,
                            Err(err) => self.toast(self.format_host_error(&err), true),
                        }
                        self.pending_cues.push(Cue::Scroll);
                    }
                    QuickItem::LibraryView => {
                        self.saved.library_view = self.saved.library_view.toggle();
                        self.save_if_enabled();
                        self.pending_cues.push(Cue::Select);
                    }
                    QuickItem::SortMode => {
                        self.saved.sort_mode = self.saved.sort_mode.next();
                        self.save_if_enabled();
                        self.rebuild_shelves_preserving_focus();
                        self.pending_cues.push(Cue::Select);
                    }
                    QuickItem::Theme => {
                        self.saved.theme = self.saved.theme.toggle();
                        self.save_if_enabled();
                        self.pending_cues.push(Cue::Select);
                    }
                    QuickItem::Accent => {
                        self.saved.accent = if btn == Button::Left {
                            self.saved.accent.prev()
                        } else {
                            self.saved.accent.next()
                        };
                        self.save_if_enabled();
                        self.pending_cues.push(Cue::Select);
                    }
                    QuickItem::Language => {
                        self.saved.lang = self.saved.lang.next();
                        self.save_if_enabled();
                        self.pending_cues.push(Cue::Select);
                    }
                    QuickItem::Sounds => {
                        self.saved.sounds = self.saved.sounds.next();
                        self.save_if_enabled();
                        self.pending_cues.push(Cue::Select);
                    }
                    QuickItem::MenuMusic => {
                        self.saved.bgm = !self.saved.bgm;
                        self.save_if_enabled();
                        self.pending_cues.push(Cue::Select);
                    }
                    QuickItem::HiddenApps => {
                        self.saved.show_hidden = !self.saved.show_hidden;
                        self.save_if_enabled();
                        self.rebuild_shelves_preserving_focus();
                        self.pending_cues.push(Cue::Select);
                    }
                    QuickItem::OpenStore if btn == Button::A => {
                        self.modal = Modal::None;
                        if self.host.can("system.open") {
                            self.open_system("store");
                        } else {
                            self.screen = Screen::StorePicks;
                            self.pending_cues.push(Cue::Select);
                        }
                    }
                    QuickItem::SettingsGrid if btn == Button::A => {
                        self.modal = Modal::None;
                        self.screen = Screen::SettingsGrid;
                        self.pending_cues.push(Cue::Select);
                    }
                    QuickItem::DeviceTools if btn == Button::A => {
                        self.modal = Modal::None;
                        self.screen = Screen::Tools;
                        self.pending_cues.push(Cue::Select);
                    }
                    QuickItem::Profiles if btn == Button::A => {
                        self.modal = Modal::None;
                        self.open_system("profiles");
                    }
                    QuickItem::Sleep if btn == Button::A => {
                        self.modal = Modal::None;
                        match self.host.power_sleep() {
                            Ok(()) => {
                                let msg = self.lang().t("Sleeping handheld...", "掌机休眠中...");
                                self.toast(msg, false);
                            }
                            Err(err) => self.toast(self.format_host_error(&err), true),
                        }
                    }
                    QuickItem::PowerMenu if btn == Button::A => {
                        self.modal = Modal::None;
                        self.open_system("power");
                    }
                    QuickItem::HomeSetupGuide if btn == Button::A => {
                        self.modal = Modal::None;
                        self.screen = Screen::SetupGuide;
                        self.pending_cues.push(Cue::Select);
                    }
                    QuickItem::SystemHome if btn == Button::A => {
                        self.modal = Modal::None;
                        if self.host.is_unconnected() || self.host.is_secondary() {
                            self.save_if_enabled();
                            self.exit_code = 0;
                            self.should_exit = true;
                        } else {
                            self.open_system("home");
                        }
                    }
                    QuickItem::AboutBanana if btn == Button::A => {
                        self.modal = Modal::None;
                        self.about_tab = 0;
                        self.screen = Screen::AboutBanana;
                        self.pending_cues.push(Cue::Select);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn on_app_options_button(&mut self, btn: Button, app_idx: usize, cursor: usize) {
        let opts = self.app_options(app_idx);
        if opts.is_empty() {
            self.modal = Modal::None;
            return;
        }
        let len = opts.len();
        let cursor = cursor.min(len - 1);
        match btn {
            Button::Up => {
                self.modal = Modal::AppOptions {
                    app_idx,
                    cursor: (cursor + len - 1) % len,
                };
                self.pending_cues.push(Cue::Scroll);
            }
            Button::Down => {
                self.modal = Modal::AppOptions {
                    app_idx,
                    cursor: (cursor + 1) % len,
                };
                self.pending_cues.push(Cue::Scroll);
            }
            Button::B | Button::X => {
                self.modal = Modal::None;
                self.pending_cues.push(Cue::Back);
            }
            Button::A => {
                let opt = opts[cursor];
                self.modal = Modal::None;
                let Some(app) = self.apps.get(app_idx).cloned() else {
                    return;
                };
                match opt {
                    AppOption::LaunchOrResume => {
                        if app.is_service() {
                            self.open_system(&format!("service_detail/{}", app.id));
                        } else if self
                            .status
                            .now_playing
                            .as_ref()
                            .is_some_and(|np| np.id == app.id && np.background)
                        {
                            self.resume_app(&app.id);
                        } else {
                            self.launch_app(&app.id);
                        }
                    }
                    AppOption::ToggleFavorite => {
                        let added = self.saved.toggle_favorite(&app.id);
                        self.save_if_enabled();
                        self.rebuild_shelves_preserving_focus();
                        let msg = if added {
                            self.lang().t("Added to Favorites", "已加入收藏夹")
                        } else {
                            self.lang().t("Removed from Favorites", "已移出收藏夹")
                        };
                        self.toast(msg, false);
                        self.pending_cues.push(Cue::Fav);
                    }
                    AppOption::TogglePin => {
                        let pinned = self.saved.toggle_pin(&app.id);
                        self.save_if_enabled();
                        self.rebuild_shelves_preserving_focus();
                        let msg = if pinned {
                            self.lang()
                                .t("Pinned to front of shelves", "已置顶到货架前排")
                        } else {
                            self.lang().t("Unpinned from front", "已取消置顶")
                        };
                        self.toast(msg, false);
                        self.pending_cues.push(Cue::Fav);
                    }
                    AppOption::ToggleHide => {
                        let hidden = self.saved.toggle_hidden(&app.id);
                        self.save_if_enabled();
                        self.rebuild_shelves_preserving_focus();
                        let msg = if hidden {
                            self.lang().t(
                                "App hidden (reveal anytime in START Menu)",
                                "已隐藏应用（可在 START 菜单随时恢复）",
                            )
                        } else {
                            self.lang()
                                .t("App restored to shelves", "已取消隐藏并恢复显示")
                        };
                        self.toast(msg, false);
                        self.pending_cues.push(Cue::Back);
                    }
                    AppOption::SystemDetail => {
                        let target = if app.is_service() {
                            format!("service_detail/{}", app.id)
                        } else {
                            format!("app_detail/{}", app.id)
                        };
                        self.open_system(&target);
                    }
                    AppOption::CheckUpdates => {
                        if self.host.is_secondary() {
                            let label = app.display_name(self.lang()).to_string();
                            let msg = match self.lang() {
                                Lang::En => format!("Requesting update for {label}..."),
                                Lang::ZhCn => format!("正在请求更新 {label}..."),
                            };
                            self.toast(msg, false);
                            self.store_busy = true;
                            self.pending_store_action =
                                Some((app.id.clone(), Some(app.id.clone()), label));
                        } else {
                            self.open_system("store/updates");
                        }
                    }
                    AppOption::ExportSaves => {
                        let dest = format!("backups/{}.zip", app.id);
                        match self.host.saves_export(&app.id, &dest) {
                            Ok(_) => {
                                let msg = match self.lang() {
                                    Lang::En => format!("Backed up to /home/{dest}"),
                                    Lang::ZhCn => format!("存档已备份至 /home/{dest}"),
                                };
                                self.toast(msg, false);
                            }
                            Err(err) => self.toast(self.format_host_error(&err), true),
                        }
                    }
                    AppOption::ClearSaves => match self.host.saves_clear(&app.id) {
                        Ok(bytes) => {
                            let msg = match self.lang() {
                                Lang::En => format!("Cleared {} saves", format_bytes(bytes)),
                                Lang::ZhCn => format!("已清空 {} 存档", format_bytes(bytes)),
                            };
                            self.toast(msg, false);
                        }
                        Err(err) => self.toast(self.format_host_error(&err), true),
                    },
                    AppOption::Uninstall => match self.host.packages_uninstall(&app.id) {
                        Ok(_) => {
                            let msg = match self.lang() {
                                Lang::En => format!("Uninstalled {}", app.name),
                                Lang::ZhCn => format!("已卸载 {}", app.display_name(Lang::ZhCn)),
                            };
                            self.toast(msg, false);
                            if let Ok(list) = self.host.apps_list(true, false) {
                                self.apps = list;
                                self.rebuild_shelves_preserving_focus();
                            }
                        }
                        Err(err) => self.toast(self.format_host_error(&err), true),
                    },
                }
            }
            _ => {}
        }
    }

    fn launch_app(&mut self, id: &str) {
        if self.host.mode() == RunMode::Preview {
            let msg = self.lang().t(
                "Preview mode: read-only, cannot launch",
                "试用模式：只读预览，无法启动应用",
            );
            self.toast(msg, true);
            return;
        }
        self.pending_cues.push(Cue::Insert);
        self.saved.last_app_id = Some(id.to_string());
        self.saved.record_local_play(id, Self::now_unix());
        self.save_if_enabled();
        if self.host.is_secondary() {
            self.secondary_launch_id = Some(id.to_string());
            self.should_exit = true;
            return;
        }
        match self.host.apps_launch(id, &[]) {
            Ok(true) => {
                self.should_exit = true;
            }
            Ok(false) => {
                let msg = match self.lang() {
                    Lang::En => format!("Standalone demo: would launch {id}"),
                    Lang::ZhCn => format!("本地演示模式：将启动 {id}"),
                };
                self.toast(msg, false);
            }
            Err(err) => self.toast(self.format_host_error(&err), true),
        }
    }

    fn resume_app(&mut self, id: &str) {
        if self.host.mode() == RunMode::Preview {
            let msg = self.lang().t(
                "Preview mode: read-only, cannot resume",
                "试用模式：只读预览，无法恢复",
            );
            self.toast(msg, true);
            return;
        }
        self.pending_cues.push(Cue::Insert);
        self.saved.last_app_id = Some(id.to_string());
        self.saved.record_local_play(id, Self::now_unix());
        self.save_if_enabled();
        if self.host.is_secondary() {
            self.secondary_launch_id = Some(id.to_string());
            self.should_exit = true;
            return;
        }
        match self.host.apps_resume(id) {
            Ok(true) => self.should_exit = true,
            Ok(false) => {
                let msg = match self.lang() {
                    Lang::En => format!("Standalone demo: would resume {id}"),
                    Lang::ZhCn => format!("本地演示模式：将恢复 {id}"),
                };
                self.toast(msg, false);
            }
            Err(err) => self.toast(self.format_host_error(&err), true),
        }
    }

    fn open_system(&mut self, target: &str) {
        if self.host.mode() == RunMode::Preview {
            let msg = self.lang().t(
                "Preview mode: read-only, cannot open system pages",
                "试用模式：只读预览，无法跳转系统页",
            );
            self.toast(msg, true);
            return;
        }
        self.save_if_enabled();
        match self.host.system_open(target) {
            Ok(true) => {
                self.pending_cues.push(Cue::Select);
                self.should_exit = true;
            }
            Ok(false) => {
                let msg = match self.lang() {
                    Lang::En => format!("Standalone demo: system.open({target})"),
                    Lang::ZhCn => format!("本地演示模式：system.open({target})"),
                };
                self.toast(msg, false);
            }
            Err(err) => self.toast(self.format_host_error(&err), true),
        }
    }

    fn format_host_error(&self, err: &HostError) -> String {
        let lang = self.lang();
        match err.code.as_str() {
            "permission_denied" => {
                if let Some(perm) = &err.permission {
                    match lang {
                        Lang::En => format!("Permission required: {perm} (enable in App Details)"),
                        Lang::ZhCn => format!("需要权限 {perm}（请在启动器详情页开启）"),
                    }
                } else {
                    lang.t(
                        "Locked until next boot after wrong confirmation",
                        "确认序列错误，已锁定至下次开机",
                    )
                    .into()
                }
            }
            "kids_mode_blocked" => lang.t("Blocked in Kids Mode", "儿童模式下不可用").into(),
            "user_cancelled" => lang.t("Cancelled", "已取消操作").into(),
            "busy" => lang
                .t("App is currently running", "应用正在运行，请先退出")
                .into(),
            _ => err.message.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn welcome_modal_dismisses_and_navigates_shelves() {
        let host = HostClient::standalone("en");
        let mut app = LauncherApp::new(host, false, false);
        assert_eq!(app.modal, Modal::Welcome);
        app.on_button(Button::A);
        assert_eq!(app.modal, Modal::None);
        assert!(app.saved.seen_welcome);

        let initial_shelf = app.shelf_idx;
        app.on_button(Button::Right);
        assert_ne!(app.shelf_idx, initial_shelf);

        // Open Quick Menu with START and toggle theme
        app.on_button(Button::Start);
        assert!(matches!(app.modal, Modal::QuickMenu { .. }));
        app.on_button(Button::B);
        assert_eq!(app.modal, Modal::None);
    }

    #[test]
    fn library_favorite_toggle_updates_favorites_shelf() {
        let host = HostClient::standalone("zh-CN");
        let mut app = LauncherApp::new(host, false, true);
        let games_idx = app
            .shelves
            .iter()
            .position(|s| s.kind == ShelfKind::Games)
            .unwrap();
        app.shelf_idx = games_idx;
        app.on_button(Button::A);
        assert_eq!(app.screen, Screen::Library);

        let fav_before = app.saved.favorites.len();
        app.on_button(Button::Y);
        assert_eq!(app.saved.favorites.len(), fav_before + 1);
        let fav_shelf = app
            .shelves
            .iter()
            .find(|s| s.kind == ShelfKind::Favorites)
            .unwrap();
        assert_eq!(fav_shelf.app_indices.len(), 1);
    }

    #[test]
    fn unconnected_mode_shows_setup_guide_and_exits_cleanly() {
        let host = HostClient::unconnected(None);
        let mut app = LauncherApp::new(host, false, false);
        assert_eq!(app.screen, Screen::SetupGuide);
        assert_eq!(app.modal, Modal::None);

        let before_theme = app.saved.theme;
        app.on_button(Button::Y);
        assert_ne!(app.saved.theme, before_theme);

        let before_accent = app.saved.accent;
        app.on_button(Button::Right);
        assert_ne!(app.saved.accent, before_accent);

        // AboutBanana returns back to SetupGuide in unconnected mode
        app.on_button(Button::X);
        assert_eq!(app.screen, Screen::AboutBanana);
        app.on_button(Button::B);
        assert_eq!(app.screen, Screen::SetupGuide);

        // Quick menu only exposes local setup items
        app.on_button(Button::Start);
        assert!(matches!(app.modal, Modal::QuickMenu { .. }));
        app.on_button(Button::B);
        assert_eq!(app.modal, Modal::None);

        // Pressing B exits cleanly with status 0
        app.on_button(Button::B);
        assert!(app.should_exit);
        assert_eq!(app.exit_code, 0);
    }

    #[test]
    fn does_not_double_swap_ab_buttons() {
        let mut host = HostClient::standalone("en");
        if let HostClient::Standalone(ref mut s) = host {
            s.hello.profile.swap_ab = true;
        }
        let mut app = LauncherApp::new(host, false, true);
        let games_idx = app
            .shelves
            .iter()
            .position(|s| s.kind == ShelfKind::Games)
            .unwrap();
        app.shelf_idx = games_idx;
        // gizlet-device-input already swaps A/B, so Button::A must enter Library!
        app.on_button(Button::A);
        assert_eq!(app.screen, Screen::Library);
        // Button::B must go back to Home!
        app.on_button(Button::B);
        assert_eq!(app.screen, Screen::Home);
    }

    #[test]
    fn grid_navigation_adapts_for_portrait_two_columns() {
        let host = HostClient::standalone("en");
        let mut app = LauncherApp::new(host, false, true);
        app.screen = Screen::Tools;
        app.grid_cols = 2;
        app.tools_cursor = 0;
        app.on_button(Button::Down);
        assert_eq!(app.tools_cursor, 2);
        app.on_button(Button::Down);
        assert_eq!(app.tools_cursor, 4);
        app.on_button(Button::Up);
        assert_eq!(app.tools_cursor, 2);
    }

    #[test]
    fn library_grid_view_toggle_and_sort_cycle() {
        let host = HostClient::standalone("en");
        let mut app = LauncherApp::new(host, false, true);
        let all_idx = app
            .shelves
            .iter()
            .position(|s| s.kind == ShelfKind::AllApps)
            .unwrap();
        app.shelf_idx = all_idx;
        app.on_button(Button::A);
        assert_eq!(app.screen, Screen::Library);
        assert_eq!(app.saved.library_view, LibraryView::Carousel);

        // L2 toggles Carousel <-> Grid
        app.on_button(Button::L2);
        assert_eq!(app.saved.library_view, LibraryView::Grid);
        app.lib_grid_cols = 3;
        app.lib_idx = 0;
        app.on_button(Button::Right);
        assert_eq!(app.lib_idx, 1);
        app.on_button(Button::Down);
        assert_eq!(app.lib_idx, 4);
        app.on_button(Button::Up);
        assert_eq!(app.lib_idx, 1);

        // R2 cycles SortMode (Recent -> Name -> Installed -> Recent)
        let before_sort = app.saved.sort_mode;
        app.on_button(Button::R2);
        assert_ne!(app.saved.sort_mode, before_sort);
    }

    #[test]
    fn search_scope_cycles_with_l2_r2() {
        let host = HostClient::standalone("en");
        let mut app = LauncherApp::new(host, false, true);
        app.screen = Screen::Search;
        app.refresh_search();
        let all_count = app.search_results.len();
        assert!(all_count > 2);

        app.on_button(Button::R2);
        assert_eq!(app.search_scope, SearchScope::Games);
        assert!(app.search_results.len() < all_count);
        assert!(app.search_results.iter().all(|&i| app.apps[i].is_game()));

        app.on_button(Button::R2);
        assert_eq!(app.search_scope, SearchScope::Apps);
        assert!(
            app.search_results
                .iter()
                .all(|&i| !app.apps[i].is_game() && !app.apps[i].is_service())
        );
    }

    #[test]
    fn secondary_mode_opens_home_launches_and_handles_store_actions() {
        use crate::host::BrokerHost;
        use std::collections::BTreeSet;

        let apps = vec![
            AppInfo {
                id: "io.gizlet.overeaten".into(),
                kind: "app".into(),
                name: "Overeaten".into(),
                localized_name: Some("吃吃吃".into()),
                category: "game".into(),
                platform: "native".into(),
                tags: Vec::new(),
                version: "1.4.0".into(),
                icon_path: None,
                color: Some("#c8553d".into()),
                background: Vec::new(),
                running: false,
                last_played_at: None,
                installed_at: None,
                has_update: false,
                is_self: false,
            },
            AppInfo {
                id: "io.gizlet.rustcraft".into(),
                kind: "app".into(),
                name: "Rustcraft".into(),
                localized_name: Some("方块世界".into()),
                category: "game".into(),
                platform: "native".into(),
                tags: Vec::new(),
                version: "0.9.1".into(),
                icon_path: None,
                color: Some("#4e8c45".into()),
                background: Vec::new(),
                running: false,
                last_played_at: None,
                installed_at: None,
                has_update: false,
                is_self: false,
            },
        ];
        let broker = BrokerHost::mock_for_test(apps, None);
        let mut app = LauncherApp::new(HostClient::Broker(Box::new(broker)), false, true);

        // Secondary mode lands directly on Home with real apps — never SetupGuide!
        assert_eq!(app.screen, Screen::Home);
        assert!(app.host.is_secondary());
        assert_eq!(app.apps.len(), 2);

        // Apply Store updates & catalog
        app.set_store_picks(crate::store::sample_picks());
        let mut updates = BTreeSet::new();
        updates.insert("io.gizlet.rustcraft".into());
        app.apply_store_updates(&updates);
        assert!(
            app.apps
                .iter()
                .find(|a| a.id == "io.gizlet.rustcraft")
                .unwrap()
                .has_update
        );

        // Store Updates tab filters to only rustcraft and triggers broker upgrade on A
        app.screen = Screen::StorePicks;
        app.store_tab = StoreTab::Updates;
        app.pick_idx = 0;
        assert_eq!(app.filtered_store_picks().len(), 1);
        app.on_button(Button::A);
        let action = app.pending_store_action.take().unwrap();
        assert_eq!(action.1.as_deref(), Some("io.gizlet.rustcraft"));
        app.store_busy = false;

        // Pressing A on an up-to-date installed Store pick launches it directly via secondary handoff!
        app.store_tab = StoreTab::Games;
        app.pick_idx = 0; // Overeaten (installed, no update)
        app.on_button(Button::A);
        assert!(app.should_exit);
        assert_eq!(
            app.secondary_launch_id.as_deref(),
            Some("io.gizlet.overeaten")
        );
        assert!(
            app.saved
                .local_last_played
                .contains_key("io.gizlet.overeaten")
        );
    }

    #[test]
    fn secondary_tools_show_locked_state_and_y_opens_setup_guide() {
        use crate::host::BrokerHost;

        let broker = BrokerHost::mock_for_test(Vec::new(), None);
        let mut app = LauncherApp::new(HostClient::Broker(Box::new(broker)), false, true);
        assert_eq!(app.unlocked_tools_count(), 0);
        assert!(!app.status.volume_known);

        app.screen = Screen::Tools;
        app.tools_cursor = 0;
        app.on_button(Button::A);
        // Should stay on Tools with a friendly unlock toast rather than failing in Files screen
        assert_eq!(app.screen, Screen::Tools);
        assert!(app.toast.is_some());

        // Pressing Y opens the 3-step Home Launcher Setup Guide and triggers transition
        app.transition_t = 1.0;
        app.on_button(Button::Y);
        assert_eq!(app.screen, Screen::SetupGuide);
        assert!(app.transition_t < 0.01);
    }

    #[test]
    fn pin_hide_bgm_and_streaming_store_updates() {
        let host = HostClient::standalone("zh-CN");
        let mut app = LauncherApp::new(host, false, true);
        let all_idx = app
            .shelves
            .iter()
            .position(|s| s.kind == ShelfKind::AllApps)
            .unwrap();
        let initial_count = app.shelves[all_idx].app_indices.len();

        // Hide the 2nd app via AppOptions modal
        let target_app_idx = app.shelves[all_idx].app_indices[1];
        let target_id = app.apps[target_app_idx].id.clone();
        let opts = app.app_options(target_app_idx);
        let hide_pos = opts
            .iter()
            .position(|&o| o == AppOption::ToggleHide)
            .unwrap();
        app.modal = Modal::AppOptions {
            app_idx: target_app_idx,
            cursor: hide_pos,
        };
        app.on_button(Button::A);
        assert!(app.saved.hidden.contains(&target_id));
        let all_after = app
            .shelves
            .iter()
            .find(|s| s.kind == ShelfKind::AllApps)
            .unwrap();
        assert_eq!(all_after.app_indices.len(), initial_count - 1);

        // Quick menu now surfaces HiddenApps & MenuMusic
        let qitems = app.quick_items();
        assert!(qitems.contains(&QuickItem::HiddenApps));
        assert!(qitems.contains(&QuickItem::MenuMusic));

        // Streaming store progress & icon cache attachment
        app.apply_store_icon_cached("io.gizlet.overeaten", "/tmp/fake-icon.png".into());
        assert_eq!(
            app.store_picks
                .iter()
                .find(|p| p.id == "io.gizlet.overeaten")
                .unwrap()
                .cached_icon_path
                .as_deref(),
            Some("/tmp/fake-icon.png")
        );
        app.apply_store_action_update(StoreActionUpdate::Progress {
            label: "吃吃吃".into(),
            detail: "Downloading 45%".into(),
        });
        assert_eq!(
            app.store_status_text.as_deref(),
            Some("吃吃吃: Downloading 45%")
        );
        app.apply_store_action_update(StoreActionUpdate::Done(StoreActionResult::Deferred {
            label: "吃吃吃".into(),
        }));
        assert!(app.store_status_text.is_none());
    }
}
