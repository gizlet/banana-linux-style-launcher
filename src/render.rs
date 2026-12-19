//! BananaOS pixel-art renderer built on `raylib-sys`.
//!
//! Designed for Mali-G31 60 FPS budgets (see Gizlet raylib performance guidelines):
//! - Background 4x4 dot-grid is baked into a single repeating texture (1 quad/frame).
//! - Pixel-stepped boxes use pure rectangle batches (zero high-segment rounded strokes).
//! - Dual OFL fonts (`PixelifySans-Medium` for ASCII + `fusion-pixel-12px` for CJK)
//!   cache glyphs and only rebuild when new characters appear, always before `BeginDrawing()`.
//! - Responsive layout adapts cleanly across 640x480 (R36S), 720x720, and 1024x768 (R36MAX2).

use crate::app::{
    AppOption, BANANA_GITHUB, BANANA_WEBSITE, LauncherApp, Modal, QuickItem, SCREEN_TITLES_ZH_SEED,
    SEARCH_LETTERS, SETTINGS_CARDS, Screen,
};
use crate::host::{AppInfo, RunMode};
use crate::i18n::{format_bytes, format_relative_time, platform_label};
use crate::qr::QrMatrix;
use crate::state::ShelfKind;
use crate::theme::{Palette, Rgba, ThemeMode, ink_on, sub_ink_on};
use raylib_sys as rl;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// Resolves the `assets/` directory across installed `.gzl` packages, `cargo run`, and dev runs.
pub fn find_assets_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("BANANA_ASSETS_DIR").filter(|p| !p.is_empty()) {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return p;
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for candidate in [dir.join("../assets"), dir.join("assets")] {
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    let cwd = PathBuf::from("assets");
    if cwd.is_dir() {
        return cwd;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets")
}

struct FontSlot {
    path: Option<CString>,
    base_size: i32,
    chars: BTreeSet<char>,
    font: Option<rl::Font>,
}

impl FontSlot {
    fn new(path: Option<PathBuf>, base_size: i32, initial_seed: &str) -> Self {
        let cpath = path
            .filter(|p| p.is_file())
            .and_then(|p| CString::new(p.as_os_str().as_bytes()).ok());
        let mut chars: BTreeSet<char> = (32u8..=126u8).map(char::from).collect();
        chars.extend([
            '·', '•', '★', '☆', '♪', '▸', '▾', '◀', '▶', '—', '…', '×', '→', '✓', '✕', '°',
        ]);
        chars.extend(initial_seed.chars().filter(|c| !c.is_control()));
        Self {
            path: cpath,
            base_size,
            chars,
            font: None,
        }
    }

    fn learn_str(&mut self, text: &str) -> bool {
        let before = self.chars.len();
        self.chars.extend(text.chars().filter(|c| !c.is_control()));
        self.chars.len() != before
    }

    fn ensure_built(&mut self, dirty: bool) {
        let Some(path) = &self.path else { return };
        if self.font.is_some() && !dirty {
            return;
        }
        let mut cps: Vec<i32> = self.chars.iter().map(|&c| c as i32).collect();
        unsafe {
            let font = rl::LoadFontEx(
                path.as_ptr(),
                self.base_size,
                cps.as_mut_ptr(),
                cps.len() as i32,
            );
            if font.texture.id == 0 {
                return;
            }
            rl::SetTextureFilter(
                font.texture,
                rl::TextureFilter::TEXTURE_FILTER_BILINEAR as i32,
            );
            if let Some(old) = self.font.replace(font) {
                rl::UnloadFont(old);
            }
        }
    }

    fn unload(&mut self) {
        if let Some(f) = self.font.take() {
            unsafe { rl::UnloadFont(f) };
        }
    }
}

pub struct Renderer {
    assets_dir: PathBuf,
    latin: FontSlot,
    cjk: FontSlot,
    cjk_dirty: bool,
    pending_glyphs: RefCell<BTreeSet<char>>,
    dot_tile: Option<(ThemeMode, rl::Texture2D)>,
    textures: HashMap<String, rl::Texture2D>,
    app_icons: HashMap<String, Option<rl::Texture2D>>,
}

impl Renderer {
    pub fn new(assets_dir: PathBuf) -> Self {
        let latin_path = Some(assets_dir.join("fonts/PixelifySans-Medium.ttf"))
            .filter(|p| p.is_file())
            .or_else(|| {
                std::env::var_os("GIZLET_FONT_DIR")
                    .map(|d| PathBuf::from(d).join("GizletSans-Regular.ttf"))
            });
        let cjk_path = Some(assets_dir.join("fonts/fusion-pixel-12px-proportional-zh_hans.ttf"))
            .filter(|p| p.is_file())
            .or_else(|| {
                std::env::var_os("GIZLET_FONT_DIR")
                    .map(|d| PathBuf::from(d).join("GizletSans-Regular.ttf"))
            });
        let mut latin = FontSlot::new(latin_path, 32, "");
        let mut cjk = FontSlot::new(cjk_path, 24, SCREEN_TITLES_ZH_SEED);
        latin.ensure_built(true);
        cjk.ensure_built(true);

        let mut r = Self {
            assets_dir,
            latin,
            cjk,
            cjk_dirty: false,
            pending_glyphs: RefCell::new(BTreeSet::new()),
            dot_tile: None,
            textures: HashMap::new(),
            app_icons: HashMap::new(),
        };
        r.preload_ui_textures();
        r
    }

    fn preload_ui_textures(&mut self) {
        let chrome = [
            "banana-16",
            "banana-24",
            "banana-32",
            "banana-48",
            "wifi@1x",
            "battery@1x",
        ];
        for name in chrome {
            let p = self.assets_dir.join(format!("chrome/{name}.png"));
            self.load_named_texture(&format!("chrome:{name}"), &p, true);
        }
        let icons = [
            "fav",
            "recent",
            "search",
            "apps",
            "store",
            "gear",
            "ports",
            "gamepad",
            "handheld",
            "cart",
            "disc",
            "music",
            "tools",
            "book",
            "moon",
            "collection",
            "computer",
            "phone",
            "files",
            "picture",
            "video",
            "joystick",
            "console",
            "sword",
        ];
        for name in icons {
            let p = self.assets_dir.join(format!("icons/{name}.png"));
            self.load_named_texture(&format!("icon:{name}"), &p, true);
        }
        let plats = [
            "nes",
            "snes",
            "gb",
            "gbc",
            "gba",
            "psp",
            "psx",
            "n64",
            "nds",
            "arcade",
            "megadrive",
            "ports",
            "pico-8",
        ];
        for name in plats {
            let p = self.assets_dir.join(format!("platforms/{name}.png"));
            self.load_named_texture(&format!("plat:{name}"), &p, false);
        }
    }

    fn load_named_texture(&mut self, key: &str, path: &Path, pixel_art: bool) {
        if !path.is_file() {
            return;
        }
        let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
            return;
        };
        let tex = unsafe { rl::LoadTexture(cpath.as_ptr()) };
        if tex.id != 0 {
            unsafe {
                rl::SetTextureFilter(
                    tex,
                    if pixel_art {
                        rl::TextureFilter::TEXTURE_FILTER_POINT as i32
                    } else {
                        rl::TextureFilter::TEXTURE_FILTER_BILINEAR as i32
                    },
                );
            }
            self.textures.insert(key.to_string(), tex);
        }
    }

    fn ensure_dot_tile(&mut self, mode: ThemeMode, pal: &Palette) -> Option<rl::Texture2D> {
        if let Some((cached_mode, tex)) = self.dot_tile
            && cached_mode == mode
        {
            return Some(tex);
        }
        if let Some((_, old)) = self.dot_tile.take() {
            unsafe { rl::UnloadTexture(old) };
        }
        let bg = pal.screen_bg;
        let dot_a = bg.mix(
            Rgba::rgb(pal.dither_a.r, pal.dither_a.g, pal.dither_a.b),
            pal.dither_a.a as f32 / 255.0,
        );
        let dot_b = bg.mix(
            Rgba::rgb(pal.dither_b.r, pal.dither_b.g, pal.dither_b.b),
            pal.dither_b.a as f32 / 255.0,
        );
        let mut pixels = [0u8; 4 * 4 * 4];
        for y in 0..4usize {
            for x in 0..4usize {
                let c = if x == 0 && y == 0 {
                    dot_a
                } else if x == 2 && y == 2 {
                    dot_b
                } else {
                    bg
                };
                let idx = (y * 4 + x) * 4;
                pixels[idx] = c.r;
                pixels[idx + 1] = c.g;
                pixels[idx + 2] = c.b;
                pixels[idx + 3] = 255;
            }
        }
        let img = rl::Image {
            data: pixels.as_mut_ptr().cast(),
            width: 4,
            height: 4,
            mipmaps: 1,
            format: rl::PixelFormat::PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 as i32,
        };
        let tex = unsafe { rl::LoadTextureFromImage(img) };
        if tex.id != 0 {
            unsafe {
                rl::SetTextureFilter(tex, rl::TextureFilter::TEXTURE_FILTER_POINT as i32);
                rl::SetTextureWrap(tex, rl::TextureWrap::TEXTURE_WRAP_REPEAT as i32);
            }
            self.dot_tile = Some((mode, tex));
            Some(tex)
        } else {
            None
        }
    }

    fn preload_app_icons(&mut self, apps: &[AppInfo]) {
        for app in apps {
            if self.app_icons.contains_key(&app.id) {
                continue;
            }
            let loaded = app
                .icon_path
                .as_deref()
                .and_then(|p| CString::new(p).ok())
                .and_then(|c| {
                    let t = unsafe { rl::LoadTexture(c.as_ptr()) };
                    if t.id != 0 {
                        unsafe {
                            rl::SetTextureFilter(
                                t,
                                rl::TextureFilter::TEXTURE_FILTER_BILINEAR as i32,
                            );
                        }
                        Some(t)
                    } else {
                        None
                    }
                });
            self.app_icons.insert(app.id.clone(), loaded);
        }
    }

    fn learn_dynamic_texts(&mut self, app: &LauncherApp) {
        let lang = app.lang();
        let mut dirty = false;
        for a in &app.apps {
            dirty |= self.cjk.learn_str(&a.name);
            if let Some(z) = &a.localized_name {
                dirty |= self.cjk.learn_str(z);
            }
        }
        for s in &app.shelves {
            dirty |= self.cjk.learn_str(s.title(lang));
            dirty |= self.cjk.learn_str(s.subtitle(lang));
        }
        for p in &app.store_picks {
            dirty |= self.cjk.learn_str(p.display_name(lang));
            dirty |= self.cjk.learn_str(p.display_desc(lang));
        }
        if let Some(np) = &app.status.now_playing {
            dirty |= self.cjk.learn_str(&np.title);
            dirty |= self.cjk.learn_str(&np.subtitle);
        }
        if let Some(t) = &app.toast {
            dirty |= self.cjk.learn_str(&t.text);
        }
        for e in &app.fs_entries {
            dirty |= self.cjk.learn_str(&e.name);
        }
        for s in &app.saves {
            dirty |= self.cjk.learn_str(&s.name);
        }
        for j in &app.downloads {
            dirty |= self.cjk.learn_str(&j.name);
        }
        {
            let mut pending = self.pending_glyphs.borrow_mut();
            if !pending.is_empty() {
                for ch in std::mem::take(&mut *pending) {
                    if !ch.is_control() && self.cjk.chars.insert(ch) {
                        dirty = true;
                    }
                }
            }
        }
        if dirty || self.cjk_dirty {
            self.cjk.ensure_built(true);
            self.cjk_dirty = false;
        }
    }

    /// Prepares textures & glyph atlases before `BeginDrawing()`, then renders the entire frame.
    pub fn draw_frame(&mut self, app: &LauncherApp, w: i32, h: i32) {
        self.preload_app_icons(&app.apps);
        self.learn_dynamic_texts(app);
        let pal = app.palette();
        let dot_tex = self.ensure_dot_tile(app.saved.theme, &pal);
        let s = (w as f32 / 640.0).min(h as f32 / 480.0).max(0.75);

        unsafe {
            rl::BeginDrawing();
            rl::ClearBackground(pal.screen_bg.to_rl());
        }

        // 1. Baked 4x4 BananaOS dot-grid backdrop (1 draw call)
        if let Some(tex) = dot_tex {
            let dot_scale = s.round().max(1.0);
            let src = rl::Rectangle {
                x: 0.0,
                y: 0.0,
                width: w as f32 / dot_scale,
                height: h as f32 / dot_scale,
            };
            let dst = rl::Rectangle {
                x: 0.0,
                y: 0.0,
                width: w as f32,
                height: h as f32,
            };
            unsafe {
                rl::DrawTexturePro(
                    tex,
                    src,
                    dst,
                    rl::Vector2 { x: 0.0, y: 0.0 },
                    0.0,
                    rl::Color {
                        r: 255,
                        g: 255,
                        b: 255,
                        a: 255,
                    },
                );
            }
        }

        // Outer screen hairline frame
        let pad = (6.0 * s).round();
        draw_rect_outline(
            pad * 0.5,
            pad * 0.5,
            w as f32 - pad,
            h as f32 - pad,
            1.0,
            pal.screen_frame,
        );

        // 2. Top BananaOS status bar
        let status_h = (32.0 * s).round();
        self.draw_status_bar(app, &pal, w as f32, status_h, s);

        // 3. Active main screen
        let content_y = status_h + (2.0 * s).round();
        let content_h = h as f32 - content_y;
        match app.screen {
            Screen::Home => self.draw_home(app, &pal, w as f32, content_y, content_h, s),
            Screen::Library => self.draw_library(app, &pal, w as f32, content_y, content_h, s),
            Screen::StorePicks => {
                self.draw_store_picks(app, &pal, w as f32, content_y, content_h, s)
            }
            Screen::Search => self.draw_search(app, &pal, w as f32, content_y, content_h, s),
            Screen::Tools => self.draw_tools_grid(app, &pal, w as f32, content_y, content_h, s),
            Screen::Files => self.draw_files(app, &pal, w as f32, content_y, content_h, s),
            Screen::Saves => self.draw_saves(app, &pal, w as f32, content_y, content_h, s),
            Screen::Storage => self.draw_storage(app, &pal, w as f32, content_y, content_h, s),
            Screen::Downloads => self.draw_downloads(app, &pal, w as f32, content_y, content_h, s),
            Screen::NowPlaying => {
                self.draw_now_playing(app, &pal, w as f32, content_y, content_h, s)
            }
            Screen::SettingsGrid => {
                self.draw_settings_grid(app, &pal, w as f32, content_y, content_h, s)
            }
            Screen::AboutBanana => self.draw_about(app, &pal, w as f32, content_y, content_h, s),
        }

        // 4. Overlays / Modals
        match &app.modal {
            Modal::None => {}
            Modal::Welcome => self.draw_welcome_modal(app, &pal, w as f32, h as f32, s),
            Modal::QuickMenu { cursor } => {
                self.draw_quick_menu_modal(app, &pal, w as f32, h as f32, s, *cursor);
            }
            Modal::AppOptions { app_idx, cursor } => {
                self.draw_app_options_modal(app, &pal, w as f32, h as f32, s, *app_idx, *cursor);
            }
        }

        // 5. Toast notification banner
        if let Some(toast) = &app.toast {
            self.draw_toast(
                &pal,
                w as f32,
                status_h + (8.0 * s).round(),
                s,
                &toast.text,
                toast.is_error,
            );
        }

        unsafe {
            rl::EndDrawing();
        }
    }

    fn draw_status_bar(&self, app: &LauncherApp, pal: &Palette, w: f32, h: f32, s: f32) {
        let mut x = (16.0 * s).round();
        let mid_y = h * 0.54;
        let font_sm = (14.0 * s).round();

        // Wi-Fi / Network indicator
        if let Some(&wifi) = self.textures.get("chrome:wifi@1x") {
            let iw = (16.0 * s).round();
            let tint = if app.status.network_online {
                pal.ink
            } else {
                pal.muted.with_alpha(0.45)
            };
            draw_tex(wifi, x, mid_y - iw * 0.5, iw, iw, tint);
            x += iw + (7.0 * s).round();
        }

        // Battery percentage + icon
        if app.host.hello().profile.battery_percent
            && let Some(pct) = app.status.battery_percent
        {
            let btxt = if app.status.battery_charging {
                format!("{pct}%+")
            } else {
                format!("{pct}%")
            };
            self.draw_text(&btxt, x, mid_y - font_sm * 0.5, font_sm, pal.ink);
            x += self.measure(&btxt, font_sm) + (5.0 * s).round();
        }
        // Pixel battery glyph
        let bw = (20.0 * s).round();
        let bh = (11.0 * s).round();
        let by = mid_y - bh * 0.5;
        draw_rect_outline(x, by, bw, bh, (1.5 * s).max(1.0), pal.ink);
        draw_rect(
            x + bw,
            by + bh * 0.28,
            (2.0 * s).max(1.0),
            bh * 0.44,
            pal.ink,
        );
        let pct_f = app.status.battery_percent.unwrap_or(50) as f32 / 100.0;
        let fill_col = if app.status.battery_charging {
            pal.green
        } else if pct_f < 0.2 {
            pal.red
        } else {
            pal.ink
        };
        let pad_b = (2.0 * s).max(1.0);
        draw_rect(
            x + pad_b,
            by + pad_b,
            ((bw - pad_b * 2.0) * pct_f).max(2.0),
            bh - pad_b * 2.0,
            fill_col,
        );
        x += bw + (12.0 * s).round();

        // Signature dark brand chip: `[🍌 BANANA STYLE]`
        let chip_h = (22.0 * s).round();
        let chip_y = mid_y - chip_h * 0.5;
        let banana_w = self.measure("BANANA", font_sm);
        let style_w = self.measure("STYLE", font_sm);
        let ico_sz = (15.0 * s).round();
        let chip_w = ico_sz + banana_w + style_w + (20.0 * s).round();
        draw_pixel_box(
            x,
            chip_y,
            chip_w,
            chip_h,
            pal.brand_bg,
            pal.rule,
            pal.brand_bg,
            pal.shade,
            (1.0 * s).max(1.0),
            false,
        );
        if let Some(&bico) = self.textures.get("chrome:banana-16") {
            draw_tex(
                bico,
                x + (6.0 * s).round(),
                mid_y - ico_sz * 0.5,
                ico_sz,
                ico_sz,
                Rgba::rgb(255, 255, 255),
            );
        }
        let tx = x + (10.0 * s).round() + ico_sz;
        self.draw_text(
            "BANANA",
            tx,
            mid_y - font_sm * 0.5,
            font_sm,
            pal.accent.base,
        );
        self.draw_text(
            "STYLE",
            tx + banana_w + (3.0 * s).round(),
            mid_y - font_sm * 0.5,
            font_sm,
            Rgba::hex(0xf1ede2),
        );
        x += chip_w + (8.0 * s).round();

        // Mode / Version tag
        let tag = if app.host.mode() == RunMode::Preview {
            "PREVIEW"
        } else if app.host.kids_mode() {
            "KIDS"
        } else {
            concat!("v", env!("CARGO_PKG_VERSION"))
        };
        self.draw_text(tag, x, mid_y - font_sm * 0.5, font_sm * 0.9, pal.muted);

        // Right side: clock + audio/download indicators
        let clock = format_local_clock(app.host.hello().profile.clock_24h);
        let cw = self.measure(&clock, font_sm);
        let mut rx = w - (16.0 * s).round() - cw;
        self.draw_text(&clock, rx, mid_y - font_sm * 0.5, font_sm, pal.ink);

        if app.status.now_playing.as_ref().is_some_and(|n| n.playing) || app.other_audio {
            let note = "♪";
            let nw = self.measure(note, font_sm);
            rx -= nw + (10.0 * s).round();
            self.draw_text(note, rx, mid_y - font_sm * 0.5, font_sm, pal.accent.base);
        }
        if !app.downloads.is_empty() {
            let dl = format!("DL {}", app.downloads.len());
            let dw = self.measure(&dl, font_sm * 0.85);
            rx -= dw + (16.0 * s).round();
            draw_pill(
                rx,
                mid_y - (9.0 * s).round(),
                dw + (10.0 * s).round(),
                (18.0 * s).round(),
                pal.accent.base,
                pal.edge,
            );
            self.draw_text(
                &dl,
                rx + (5.0 * s).round(),
                mid_y - font_sm * 0.42,
                font_sm * 0.85,
                ink_on(pal.accent.base),
            );
        }
    }

    fn draw_home(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        top_y: f32,
        avail_h: f32,
        s: f32,
    ) {
        let lang = app.lang();
        let pad_x = (16.0 * s).round();
        let footer_h = (36.0 * s).round();
        let prog_h = (16.0 * s).round();
        let dock_h = (158.0 * s).round();
        let hero_h =
            (avail_h - footer_h - prog_h - dock_h - (16.0 * s).round()).max((138.0 * s).round());
        let hero_x = pad_x;
        let hero_w = w - pad_x * 2.0;

        let Some(shelf) = app.current_shelf() else {
            return;
        };

        // --- Upper Hero Sheet (BananaOS top-screen style) ---
        let sheet_bg = pal.sheet_fill(shelf.tint);
        draw_hero_sheet(hero_x, top_y, hero_w, hero_h, sheet_bg, pal, s);

        let cx = hero_x + hero_w * 0.5;
        let pill_w = (hero_w * 0.62).min(380.0 * s);
        let pill_h = (40.0 * s).round();
        let pill_x = cx - pill_w * 0.5;
        let pill_y = top_y + hero_h - pill_h - (12.0 * s).round();

        let icon_box = (52.0 * s).round();
        let num_sz = (18.0 * s).round();
        let lbl_sz = (10.5 * s).round();
        let cluster_h = icon_box + (8.0 * s).round() + num_sz + (2.0 * s).round() + lbl_sz;
        let upper_space = (pill_y - top_y - (6.0 * s).round()).max(cluster_h);
        let icon_y = top_y + ((upper_space - cluster_h) * 0.5).max(8.0 * s).round();
        draw_icon_badge(cx - icon_box * 0.5, icon_y, icon_box, pal, s);
        self.draw_shelf_icon(
            shelf,
            cx - icon_box * 0.34,
            icon_y + icon_box * 0.16,
            icon_box * 0.68,
        );

        // Stats row (3 columns just like BananaOS's GAMES / PLAYED / TIME)
        let stats_y = icon_y + icon_box + (8.0 * s).round();
        let (v1, l1, v2, l2, v3, l3) = match &shelf.kind {
            ShelfKind::StorePicks => (
                app.store_picks.len().to_string(),
                lang.t("PICKS", "精选"),
                app.downloads.len().to_string(),
                lang.t("QUEUE", "下载队列"),
                if app.status.network_online {
                    lang.t("ONLINE", "在线").into()
                } else {
                    lang.t("OFFLINE", "离线").into()
                },
                lang.t("STORE", "商店状态"),
            ),
            ShelfKind::Tools => (
                app.host.hello().capabilities.len().to_string(),
                lang.t("PERMS", "已授权"),
                app.downloads.len().to_string(),
                lang.t("DOWNLOADS", "下载任务"),
                format!("{}%", app.status.volume),
                lang.t("VOLUME", "音量"),
            ),
            ShelfKind::AboutBanana => (
                "MIT".into(),
                lang.t("LICENSE", "开源协议"),
                "OFL".into(),
                lang.t("FONTS", "像素字体"),
                "CC0".into(),
                lang.t("ICONS", "平台图标"),
            ),
            _ => {
                let total = shelf.app_indices.len();
                let played = shelf
                    .app_indices
                    .iter()
                    .filter(|&&i| app.apps[i].last_played_at.is_some())
                    .count();
                let updates = shelf
                    .app_indices
                    .iter()
                    .filter(|&&i| app.apps[i].has_update)
                    .count();
                (
                    total.to_string(),
                    lang.t("ITEMS", "条目"),
                    played.to_string(),
                    lang.t("PLAYED", "已玩"),
                    updates.to_string(),
                    lang.t("UPDATES", "可更新"),
                )
            }
        };
        let col_gap = (104.0 * s).round();
        for (idx, (val, lbl)) in [(v1, l1), (v2, l2), (v3, l3)].iter().enumerate() {
            let col_x = cx + (idx as f32 - 1.0) * col_gap;
            self.draw_text_centered(val, col_x, stats_y, num_sz, pal.ink);
            self.draw_text_centered(
                lbl,
                col_x,
                stats_y + num_sz + (2.0 * s).round(),
                lbl_sz,
                pal.muted,
            );
        }

        // Bottom pill inside Hero Sheet: LAST PLAYED / NOW PLAYING / BananaOS Website card
        draw_pixel_box(
            pill_x,
            pill_y,
            pill_w,
            pill_h,
            pal.panel_body,
            pal.edge,
            pal.panel_band,
            pal.shade,
            (1.5 * s).max(1.0),
            true,
        );

        let art_sz = pill_h - (10.0 * s).round();
        let art_x = pill_x + (6.0 * s).round();
        let art_y = pill_y + (5.0 * s).round();
        let text_x = art_x + art_sz + (10.0 * s).round();
        let max_tw = pill_w - (text_x - pill_x) - (10.0 * s).round();

        if let Some(err) = &app.apps_error {
            self.draw_text(
                lang.t("PERMISSION NEEDED", "需要权限"),
                text_x - art_sz,
                pill_y + (5.0 * s).round(),
                (10.0 * s).round(),
                pal.red,
            );
            let clipped = self.fit(err, pill_w - (18.0 * s).round(), (12.0 * s).round());
            self.draw_text(
                &clipped,
                text_x - art_sz,
                pill_y + (19.0 * s).round(),
                (12.0 * s).round(),
                pal.ink,
            );
        } else if shelf.kind == ShelfKind::AboutBanana {
            if let Some(&bico) = self.textures.get("chrome:banana-32") {
                draw_tex(bico, art_x, art_y, art_sz, art_sz, Rgba::rgb(255, 255, 255));
            }
            self.draw_text(
                lang.t("INSPIRED BY BANANAOS", "设计致敬 BANANAOS"),
                text_x,
                pill_y + (5.0 * s).round(),
                (10.0 * s).round(),
                pal.accent_text(),
            );
            self.draw_text(
                "bananaos-cfw.dev  ·  GitHub",
                text_x,
                pill_y + (19.0 * s).round(),
                (13.0 * s).round(),
                pal.ink,
            );
        } else if let Some(np) = &app.status.now_playing
            && np.playing
            && !app.host.kids_mode()
        {
            if let Some(&mico) = self.textures.get("icon:music") {
                draw_tex(mico, art_x, art_y, art_sz, art_sz, Rgba::rgb(255, 255, 255));
            }
            self.draw_text(
                lang.t("NOW PLAYING  ·  PRESS X", "正在后台播放 · 按 X 切回"),
                text_x,
                pill_y + (5.0 * s).round(),
                (10.0 * s).round(),
                pal.accent_text(),
            );
            let title = self.fit(
                &format!("{} — {}", np.title, np.subtitle),
                max_tw,
                (13.0 * s).round(),
            );
            self.draw_text(
                &title,
                text_x,
                pill_y + (19.0 * s).round(),
                (13.0 * s).round(),
                pal.ink,
            );
        } else if let Some(&first_idx) = shelf.app_indices.first() {
            let featured = &app.apps[first_idx];
            self.draw_app_thumb(featured, art_x, art_y, art_sz, pal, s);
            self.draw_text(
                lang.t("LAST PLAYED", "最近游玩"),
                text_x,
                pill_y + (5.0 * s).round(),
                (10.0 * s).round(),
                pal.muted,
            );
            let name = self.fit(featured.display_name(lang), max_tw, (13.5 * s).round());
            self.draw_text(
                &name,
                text_x,
                pill_y + (19.0 * s).round(),
                (13.5 * s).round(),
                pal.ink,
            );
        } else {
            self.draw_shelf_icon(shelf, art_x, art_y, art_sz);
            self.draw_text(
                lang.t("SHELF", "货架"),
                text_x,
                pill_y + (5.0 * s).round(),
                (10.0 * s).round(),
                pal.muted,
            );
            let sub = self.fit(shelf.subtitle(lang), max_tw, (13.0 * s).round());
            self.draw_text(
                &sub,
                text_x,
                pill_y + (19.0 * s).round(),
                (13.0 * s).round(),
                pal.ink,
            );
        }

        // --- Lower Dock (BananaOS bottom-screen style) ---
        let dock_y = top_y + hero_h + (8.0 * s).round();
        let prev_title = if app.shelves.len() > 1 {
            let pi = (app.shelf_idx + app.shelves.len() - 1) % app.shelves.len();
            app.shelves[pi].title(lang)
        } else {
            ""
        };
        let next_title = if app.shelves.len() > 1 {
            let ni = (app.shelf_idx + 1) % app.shelves.len();
            app.shelves[ni].title(lang)
        } else {
            ""
        };
        self.draw_lr_header(
            pal,
            pad_x,
            dock_y,
            w - pad_x * 2.0,
            prev_title,
            next_title,
            s,
        );

        let bubble_y = dock_y + (20.0 * s).round();
        let bubble_h = (52.0 * s).round();
        let bubble_w = (w - pad_x * 2.0).min(460.0 * s);
        let count_sub = match &shelf.kind {
            ShelfKind::AboutBanana => shelf.subtitle(lang).to_string(),
            ShelfKind::Tools => shelf.subtitle(lang).to_string(),
            ShelfKind::StorePicks => format!(
                "{} · {}",
                shelf.subtitle(lang),
                if app.store_loaded {
                    format!("{} {}", app.store_picks.len(), lang.t("apps", "款"))
                } else {
                    lang.t("Loading...", "加载中...").into()
                }
            ),
            _ => format!(
                "{} · {} {}",
                shelf.subtitle(lang),
                shelf.app_indices.len(),
                lang.t("items", "项")
            ),
        };
        self.draw_speech_bubble(
            pal,
            (w - bubble_w) * 0.5,
            bubble_y,
            bubble_w,
            bubble_h,
            shelf.title(lang),
            &count_sub,
            s,
        );

        // 5-slot icon carousel track with raised Banana Yellow START focus frame
        let track_y = bubble_y + bubble_h + (18.0 * s).round();
        let scroll = app.shelf_scroll_pos();
        self.draw_slot_carousel(
            pal,
            w,
            track_y,
            s,
            app.shelves.len(),
            app.shelf_idx,
            scroll,
            lang.t("START", "进入"),
            |idx, x, y, sz| {
                self.draw_shelf_icon(&app.shelves[idx], x, y, sz);
            },
        );

        // Progress bar + Footer keycaps
        let prog_y = top_y + avail_h - footer_h - prog_h - (2.0 * s).round();
        self.draw_progress_rail(
            pal,
            pad_x,
            prog_y,
            w - pad_x * 2.0,
            app.shelf_idx,
            app.shelves.len(),
            s,
        );

        let footer_y = top_y + avail_h - footer_h;
        let x_hint = if app.status.now_playing.is_some() && !app.host.kids_mode() {
            lang.t("Resume", "继续播放")
        } else {
            lang.t("Quick Play", "快速启动")
        };
        let theme_hint = match app.saved.theme {
            ThemeMode::Dark => lang.t("Light", "浅色"),
            ThemeMode::Light => lang.t("Dark", "暗色"),
        };
        self.draw_keycap_footer(
            pal,
            pad_x,
            footer_y,
            w - pad_x * 2.0,
            s,
            &[
                ("Y", theme_hint, false),
                ("SELECT", lang.t("Search", "搜索"), false),
                ("START", lang.t("Menu", "菜单"), false),
                ("X", x_hint, false),
            ],
        );
    }

    fn draw_library(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        top_y: f32,
        avail_h: f32,
        s: f32,
    ) {
        let lang = app.lang();
        let pad_x = (16.0 * s).round();
        let footer_h = (36.0 * s).round();
        let prog_h = (16.0 * s).round();
        let dock_h = (158.0 * s).round();
        let hero_h =
            (avail_h - footer_h - prog_h - dock_h - (16.0 * s).round()).max((138.0 * s).round());
        let hero_w = w - pad_x * 2.0;

        let Some(shelf) = app.current_shelf() else {
            return;
        };
        let sheet_bg = pal.sheet_fill(shelf.tint);
        draw_hero_sheet(pad_x, top_y, hero_w, hero_h, sheet_bg, pal, s);

        let is_fav = app
            .current_lib_app()
            .is_some_and(|(_, a)| app.saved.favorites.contains(&a.id));

        if let Some((_, item)) = app.current_lib_app() {
            let art_sz = (hero_h - (30.0 * s).round()).clamp(84.0 * s, 140.0 * s);
            let art_x = pad_x + (20.0 * s).round();
            let art_y = top_y + (hero_h - art_sz) * 0.5;
            // Subtle BananaOS floor shadow + framed cover box
            draw_rect(
                art_x + (3.0 * s).round(),
                art_y + art_sz + (2.0 * s).round(),
                art_sz - (6.0 * s).round(),
                (4.0 * s).round(),
                pal.floor,
            );
            self.draw_app_thumb(item, art_x, art_y, art_sz, pal, s);

            // Glint sweep every 5 seconds
            let phase = app.elapsed % 5.0;
            if phase < 0.55 {
                let p = phase / 0.55;
                let gx = art_x + (p * 1.4 - 0.2) * art_sz;
                let gw = art_sz * 0.22;
                let x0 = gx.max(art_x + 2.0);
                let x1 = (gx + gw).min(art_x + art_sz - 2.0);
                if x1 > x0 {
                    draw_rect(
                        x0,
                        art_y + 2.0,
                        x1 - x0,
                        art_sz - 4.0,
                        Rgba::new(255, 255, 255, 42),
                    );
                }
            }

            let info_x = art_x + art_sz + (20.0 * s).round();
            let info_w = pad_x + hero_w - info_x - (16.0 * s).round();
            let title_sz = (20.0 * s).round();
            let sub_sz = (12.5 * s).round();
            let title = self.fit(item.display_name(lang), info_w, title_sz);
            let mut iy = top_y + (16.0 * s).round();
            self.draw_text(&title, info_x, iy, title_sz, pal.ink);
            iy += title_sz + (5.0 * s).round();

            let plat = platform_label(&item.platform, lang);
            let meta = format!(
                "{}  ·  v{}",
                plat,
                if item.version.is_empty() {
                    "1.0"
                } else {
                    &item.version
                }
            );
            self.draw_text(&meta, info_x, iy, sub_sz, pal.muted);
            iy += sub_sz + (8.0 * s).round();

            draw_rect(info_x, iy, info_w, 1.0, pal.rule);
            iy += (10.0 * s).round();

            // 3 metadata columns
            let now = LauncherApp::now_unix();
            let played_txt = format_relative_time(item.last_played_at, now, lang);
            let cat_txt = if item.is_service() {
                lang.t("Service", "服务")
            } else if item.is_game() {
                lang.t("Game", "游戏")
            } else {
                lang.t("App", "应用")
            };
            let status_txt = if item.running {
                lang.t("Running", "运行中")
            } else if item.has_update {
                lang.t("Update", "可更新")
            } else {
                lang.t("Ready", "就绪")
            };
            let col_w = info_w / 3.0;
            for (ci, (val, lbl)) in [
                (cat_txt, lang.t("TYPE", "类型")),
                (played_txt.as_str(), lang.t("LAST PLAYED", "上次游玩")),
                (status_txt, lang.t("STATUS", "状态")),
            ]
            .iter()
            .enumerate()
            {
                let cx = info_x + ci as f32 * col_w;
                let vfit = self.fit(val, col_w - 6.0, (14.5 * s).round());
                self.draw_text(&vfit, cx, iy, (14.5 * s).round(), pal.ink);
                self.draw_text(
                    lbl,
                    cx,
                    iy + (18.0 * s).round(),
                    (10.0 * s).round(),
                    pal.muted,
                );
            }
            iy += (36.0 * s).round();

            // Badges row (FAV, UPDATE, RUNNING, BG AUDIO)
            let mut bx = info_x;
            let bh = (18.0 * s).round();
            if is_fav {
                bx += self.draw_badge(
                    bx,
                    iy,
                    bh,
                    lang.t("★ FAV", "★ 已收藏"),
                    pal.fav_body,
                    pal.fav_border,
                    pal.fav_ink,
                    s,
                ) + (6.0 * s).round();
            }
            if item.has_update {
                bx += self.draw_badge(
                    bx,
                    iy,
                    bh,
                    lang.t("UPDATE", "有更新"),
                    pal.accent.base,
                    pal.edge,
                    ink_on(pal.accent.base),
                    s,
                ) + (6.0 * s).round();
            }
            if item.running {
                bx += self.draw_badge(
                    bx,
                    iy,
                    bh,
                    lang.t("RUNNING", "运行中"),
                    pal.green,
                    pal.edge,
                    ink_on(pal.green),
                    s,
                ) + (6.0 * s).round();
            }
            if item.supports_background_audio() {
                self.draw_badge(
                    bx,
                    iy,
                    bh,
                    lang.t("♪ BG AUDIO", "♪ 后台音频"),
                    pal.chip_body,
                    pal.rule,
                    pal.ink,
                    s,
                );
            }
        } else {
            let cy = top_y + hero_h * 0.44;
            self.draw_text_centered(
                lang.t("No items on this shelf yet", "该货架暂时为空"),
                w * 0.5,
                cy,
                (18.0 * s).round(),
                pal.ink,
            );
            self.draw_text_centered(
                lang.t(
                    "Press Y on any app to add to Favorites, or browse Gizlet Store",
                    "在任意应用上按 Y 键加入收藏，或前往 Gizlet 商店安装",
                ),
                w * 0.5,
                cy + (26.0 * s).round(),
                (12.5 * s).round(),
                pal.muted,
            );
        }

        // Lower dock
        let dock_y = top_y + hero_h + (8.0 * s).round();
        let count = shelf.app_indices.len();
        let prev_name = if count > 1 {
            let pi = (app.lib_idx + count - 1) % count;
            app.apps[shelf.app_indices[pi]].display_name(lang)
        } else {
            ""
        };
        let next_name = if count > 1 {
            let ni = (app.lib_idx + 1) % count;
            app.apps[shelf.app_indices[ni]].display_name(lang)
        } else {
            ""
        };
        self.draw_lr_header(pal, pad_x, dock_y, hero_w, prev_name, next_name, s);

        let bubble_y = dock_y + (20.0 * s).round();
        let bubble_h = (52.0 * s).round();
        let bubble_w = hero_w.min(460.0 * s);
        let (btitle, bsub) = if let Some((_, item)) = app.current_lib_app() {
            (
                item.display_name(lang).to_string(),
                format!(
                    "{}  ·  {}",
                    shelf.title(lang),
                    platform_label(&item.platform, lang)
                ),
            )
        } else {
            (
                shelf.title(lang).to_string(),
                shelf.subtitle(lang).to_string(),
            )
        };
        self.draw_speech_bubble(
            pal,
            (w - bubble_w) * 0.5,
            bubble_y,
            bubble_w,
            bubble_h,
            &btitle,
            &bsub,
            s,
        );

        let track_y = bubble_y + bubble_h + (18.0 * s).round();
        let scroll = app.lib_scroll_pos();
        self.draw_slot_carousel(
            pal,
            w,
            track_y,
            s,
            count,
            app.lib_idx,
            scroll,
            lang.t("START", "开始"),
            |idx, x, y, sz| {
                let a = &app.apps[shelf.app_indices[idx]];
                self.draw_app_thumb(a, x, y, sz, pal, s);
            },
        );

        let prog_y = top_y + avail_h - footer_h - prog_h - (2.0 * s).round();
        self.draw_progress_rail(pal, pad_x, prog_y, hero_w, app.lib_idx, count, s);

        let footer_y = top_y + avail_h - footer_h;
        self.draw_keycap_footer(
            pal,
            pad_x,
            footer_y,
            hero_w,
            s,
            &[
                ("B", lang.t("Back", "返回"), false),
                ("X", lang.t("Options", "选项"), false),
                ("SELECT", lang.t("Search", "搜索"), false),
                ("Y", lang.t("Fav", "收藏"), is_fav),
            ],
        );
    }

    fn draw_store_picks(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        top_y: f32,
        avail_h: f32,
        s: f32,
    ) {
        let lang = app.lang();
        let pad_x = (16.0 * s).round();
        let footer_h = (36.0 * s).round();
        let prog_h = (16.0 * s).round();
        let dock_h = (158.0 * s).round();
        let hero_h =
            (avail_h - footer_h - prog_h - dock_h - (16.0 * s).round()).max((138.0 * s).round());
        let hero_w = w - pad_x * 2.0;

        let tint = app
            .store_picks
            .get(app.pick_idx)
            .and_then(|p| p.color.as_deref().and_then(Rgba::from_hex_str))
            .unwrap_or_else(|| Rgba::hex(0xf0832c));
        draw_hero_sheet(pad_x, top_y, hero_w, hero_h, pal.sheet_fill(tint), pal, s);

        if let Some(pick) = app.store_picks.get(app.pick_idx) {
            let art_sz = (hero_h - (36.0 * s).round()).clamp(80.0 * s, 128.0 * s);
            let art_x = pad_x + (20.0 * s).round();
            let art_y = top_y + (hero_h - art_sz) * 0.5;
            self.draw_color_card(art_x, art_y, art_sz, tint, pick.display_name(lang), pal, s);

            let info_x = art_x + art_sz + (20.0 * s).round();
            let info_w = pad_x + hero_w - info_x - (16.0 * s).round();
            let mut iy = top_y + (16.0 * s).round();
            self.draw_text(
                "GIZLET STORE PICKS",
                info_x,
                iy,
                (10.5 * s).round(),
                pal.accent.base,
            );
            iy += (15.0 * s).round();
            let title = self.fit(pick.display_name(lang), info_w, (20.0 * s).round());
            self.draw_text(&title, info_x, iy, (20.0 * s).round(), pal.ink);
            iy += (25.0 * s).round();
            let meta = format!(
                "{}  ·  {}  ·  v{}",
                platform_label(&pick.platform, lang),
                pick.repo,
                if pick.version.is_empty() {
                    "latest"
                } else {
                    &pick.version
                }
            );
            let mfit = self.fit(&meta, info_w, (11.5 * s).round());
            self.draw_text(&mfit, info_x, iy, (11.5 * s).round(), pal.muted);
            iy += (18.0 * s).round();
            draw_rect(info_x, iy, info_w, 1.0, pal.rule);
            iy += (10.0 * s).round();
            self.draw_wrapped(
                pick.display_desc(lang),
                info_x,
                iy,
                info_w,
                (13.0 * s).round(),
                3,
                pal.ink,
            );
        } else {
            let msg = if app.store_loaded {
                lang.t(
                    "Could not reach Gizlet Store — press X to open built-in Store",
                    "暂未拉取到商店列表，按 X 打开内置商店",
                )
            } else {
                lang.t(
                    "Fetching popular Gizlets from gizlet.io...",
                    "正在从 gizlet.io 拉取热门应用...",
                )
            };
            self.draw_text_centered(
                msg,
                w * 0.5,
                top_y + hero_h * 0.48,
                (14.5 * s).round(),
                pal.ink,
            );
        }

        let dock_y = top_y + hero_h + (8.0 * s).round();
        let count = app.store_picks.len();
        let prev_t = if count > 1 {
            app.store_picks[(app.pick_idx + count - 1) % count].display_name(lang)
        } else {
            ""
        };
        let next_t = if count > 1 {
            app.store_picks[(app.pick_idx + 1) % count].display_name(lang)
        } else {
            ""
        };
        self.draw_lr_header(pal, pad_x, dock_y, hero_w, prev_t, next_t, s);

        let bubble_y = dock_y + (20.0 * s).round();
        let bubble_h = (52.0 * s).round();
        let bubble_w = hero_w.min(460.0 * s);
        let (bt, bs) = if let Some(pick) = app.store_picks.get(app.pick_idx) {
            (pick.display_name(lang).to_string(), pick.repo.clone())
        } else {
            (
                lang.t("Gizlet Store", "Gizlet 商店").into(),
                "gizlet.io".into(),
            )
        };
        self.draw_speech_bubble(
            pal,
            (w - bubble_w) * 0.5,
            bubble_y,
            bubble_w,
            bubble_h,
            &bt,
            &bs,
            s,
        );

        let track_y = bubble_y + bubble_h + (18.0 * s).round();
        let scroll = app.pick_scroll_pos();
        self.draw_slot_carousel(
            pal,
            w,
            track_y,
            s,
            count,
            app.pick_idx,
            scroll,
            lang.t("VIEW", "详情"),
            |idx, x, y, sz| {
                let p = &app.store_picks[idx];
                let col = p
                    .color
                    .as_deref()
                    .and_then(Rgba::from_hex_str)
                    .unwrap_or_else(|| Rgba::hex(0xf0832c));
                self.draw_color_card(x, y, sz, col, p.display_name(lang), pal, s);
            },
        );

        let prog_y = top_y + avail_h - footer_h - prog_h - (2.0 * s).round();
        self.draw_progress_rail(pal, pad_x, prog_y, hero_w, app.pick_idx, count, s);

        let footer_y = top_y + avail_h - footer_h;
        self.draw_keycap_footer(
            pal,
            pad_x,
            footer_y,
            hero_w,
            s,
            &[
                ("B", lang.t("Back", "返回"), false),
                ("A", lang.t("Store Page", "打开详情"), false),
                ("X", lang.t("All Store", "全部商店"), false),
                ("Y", lang.t("Updates", "检查更新"), false),
            ],
        );
    }

    fn draw_search(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        top_y: f32,
        avail_h: f32,
        s: f32,
    ) {
        let lang = app.lang();
        let pad_x = (16.0 * s).round();
        let panel_w = w - pad_x * 2.0;
        let footer_h = (36.0 * s).round();

        // Header bar
        let hdr_h = (34.0 * s).round();
        draw_pixel_box(
            pad_x,
            top_y,
            panel_w,
            hdr_h,
            pal.panel_body,
            pal.edge,
            pal.panel_band,
            pal.shade,
            (1.5 * s).max(1.0),
            true,
        );
        self.draw_text(
            lang.t("Quick Filter (A-Z)", "字母快速筛选"),
            pad_x + (12.0 * s).round(),
            top_y + (9.0 * s).round(),
            (15.0 * s).round(),
            pal.ink,
        );
        let cnt = format!(
            "{} {}",
            app.search_results.len(),
            lang.t("matches", "项结果")
        );
        let cw = self.measure(&cnt, (13.0 * s).round());
        self.draw_text(
            &cnt,
            pad_x + panel_w - cw - (12.0 * s).round(),
            top_y + (10.0 * s).round(),
            (13.0 * s).round(),
            pal.accent.base,
        );

        // Letter ribbon
        let rib_y = top_y + hdr_h + (8.0 * s).round();
        let rib_h = (28.0 * s).round();
        draw_pixel_box(
            pad_x,
            rib_y,
            panel_w,
            rib_h,
            pal.track_bg,
            pal.rule,
            pal.track_hi,
            pal.shade,
            1.0,
            false,
        );
        let visible_slots = 13usize;
        let half = visible_slots / 2;
        let cell_w = (panel_w - (12.0 * s).round()) / visible_slots as f32;
        for slot in 0..visible_slots {
            let idx =
                (app.search_letter_idx + SEARCH_LETTERS.len() + slot - half) % SEARCH_LETTERS.len();
            let cx = pad_x + (6.0 * s).round() + slot as f32 * cell_w;
            let active = idx == app.search_letter_idx;
            let label = match SEARCH_LETTERS[idx] {
                None => lang.t("ALL", "全部").to_string(),
                Some(c) => c.to_string(),
            };
            if active {
                draw_pixel_box(
                    cx + 1.0,
                    rib_y + (3.0 * s).round(),
                    cell_w - 2.0,
                    rib_h - (6.0 * s).round(),
                    pal.accent.base,
                    pal.edge,
                    pal.accent.light,
                    pal.shade,
                    1.0,
                    false,
                );
                self.draw_text_centered(
                    &label,
                    cx + cell_w * 0.5,
                    rib_y + (7.0 * s).round(),
                    (13.0 * s).round(),
                    ink_on(pal.accent.base),
                );
            } else {
                self.draw_text_centered(
                    &label,
                    cx + cell_w * 0.5,
                    rib_y + (7.0 * s).round(),
                    (12.5 * s).round(),
                    pal.muted,
                );
            }
        }

        // Filtered results list
        let list_y = rib_y + rib_h + (8.0 * s).round();
        let list_h = avail_h - (list_y - top_y) - footer_h - (8.0 * s).round();
        draw_pixel_box(
            pad_x,
            list_y,
            panel_w,
            list_h,
            pal.panel_body,
            pal.edge,
            pal.panel_band,
            pal.shade,
            (1.5 * s).max(1.0),
            true,
        );

        let row_h = (36.0 * s).round();
        let max_rows = ((list_h - (12.0 * s).round()) / row_h).floor().max(1.0) as usize;
        let start = if app.search_cursor >= max_rows {
            app.search_cursor + 1 - max_rows
        } else {
            0
        };
        if app.search_results.is_empty() {
            self.draw_text_centered(
                lang.t("No matching apps", "没有匹配的应用"),
                w * 0.5,
                list_y + list_h * 0.45,
                (15.0 * s).round(),
                pal.muted,
            );
        } else {
            for (vi, &app_idx) in app
                .search_results
                .iter()
                .skip(start)
                .take(max_rows)
                .enumerate()
            {
                let abs_i = start + vi;
                let ry = list_y + (6.0 * s).round() + vi as f32 * row_h;
                let selected = abs_i == app.search_cursor;
                let a = &app.apps[app_idx];
                if selected {
                    draw_pixel_box(
                        pad_x + (6.0 * s).round(),
                        ry,
                        panel_w - (12.0 * s).round(),
                        row_h - (3.0 * s).round(),
                        pal.accent.base,
                        pal.edge,
                        pal.accent.light,
                        pal.shade,
                        1.0,
                        false,
                    );
                }
                let fg = if selected {
                    ink_on(pal.accent.base)
                } else {
                    pal.ink
                };
                let sub_fg = if selected {
                    sub_ink_on(pal.accent.base)
                } else {
                    pal.muted
                };
                let ico_sz = row_h - (10.0 * s).round();
                self.draw_app_thumb(
                    a,
                    pad_x + (12.0 * s).round(),
                    ry + (3.0 * s).round(),
                    ico_sz,
                    pal,
                    s,
                );
                let tx = pad_x + (20.0 * s).round() + ico_sz;
                let name = self.fit(a.display_name(lang), panel_w * 0.55, (14.5 * s).round());
                self.draw_text(&name, tx, ry + (8.0 * s).round(), (14.5 * s).round(), fg);

                let right_txt = format!(
                    "{}{}",
                    if app.saved.favorites.contains(&a.id) {
                        "★ "
                    } else {
                        ""
                    },
                    platform_label(&a.platform, lang)
                );
                let rw = self.measure(&right_txt, (12.0 * s).round());
                self.draw_text(
                    &right_txt,
                    pad_x + panel_w - rw - (16.0 * s).round(),
                    ry + (10.0 * s).round(),
                    (12.0 * s).round(),
                    sub_fg,
                );
            }
        }

        let footer_y = top_y + avail_h - footer_h;
        self.draw_keycap_footer(
            pal,
            pad_x,
            footer_y,
            panel_w,
            s,
            &[
                ("B", lang.t("Back", "返回"), false),
                ("L/R", lang.t("Letter", "切字母"), false),
                ("Y", lang.t("Fav", "收藏"), false),
                ("A", lang.t("Launch", "启动"), false),
            ],
        );
    }

    fn draw_tools_grid(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        top_y: f32,
        avail_h: f32,
        s: f32,
    ) {
        let lang = app.lang();
        let cards = [
            ("files", lang.t("External Files", "外部文件"), lang.t("TF2 & USB storage", "TF2 与 U 盘浏览"), "fs.external", lang.t("Browse TF2/USB volumes, create folders, delete files, or install local .gzl packages.", "浏览 TF2 卡与 USB 存储卷，创建/删除文件，或直接安装本地 .gzl 安装包。")),
            ("cart", lang.t("Save Vault", "存档保险箱"), lang.t("backup, restore, clear", "导出、恢复与清空"), "saves.manage", lang.t("Inspect every app's save folder size, export zip backups to /home, restore, or clear saves.", "查看所有应用存档占用，一键导出备份至 /home，支持安全恢复与清空。")),
            ("disc", lang.t("Storage & Apps", "存储与包管理"), lang.t("space & uninstall", "空间分析与卸载"), "packages.manage", lang.t("Check data partition free space, shared runtimes, per-app sizes, and uninstall packages.", "查看数据分区空间、共享运行时与应用体积，支持卸载应用并自动回收孤儿运行时。")),
            ("store", lang.t("Downloads", "下载队列"), lang.t("Store install queue", "商店下载与取消"), "status.read", lang.t("Monitor active Gizlet Store downloads and cancel pending installs.", "查看 Gizlet 商店实时下载进度，支持取消排队中的安装任务。")),
            ("music", lang.t("Now Playing", "正在播放"), lang.t("background media", "后台音乐控制"), "device.control", lang.t("Play, pause, skip tracks, adjust music volume, or jump back into the background audio app.", "控制后台音频应用的播放、暂停、切歌与音乐音量，或直接切回前台。")),
            ("gear", lang.t("System Settings", "系统设置"), lang.t("6-card settings hub", "跳转质子 OS 设置"), "system.open", lang.t("Jump straight to Gizlet OS Display, Wi-Fi, Bluetooth, Controls, Profiles, and OTA Updates.", "以 BananaOS 六宫格风格直达质子 OS 显示、网络、控制、档案与系统更新页。")),
        ];
        let active = cards[app.tools_cursor.min(cards.len() - 1)];
        let granted = app.host.can(active.3);
        let badge = if granted {
            format!("{}  [{}]", active.3, lang.t("GRANTED", "已授权"))
        } else {
            format!("{}  [{}]", active.3, lang.t("OFF", "未授权"))
        };
        self.draw_six_card_hub(
            pal,
            w,
            top_y,
            avail_h,
            s,
            lang.t("DEVICE TOOLS", "设备工具箱"),
            active.0,
            active.1,
            &badge,
            active.4,
            &cards.map(|c| (c.0, c.1, c.2)),
            app.tools_cursor,
            lang.t("Choose a tool", "选择一个工具"),
            lang.t("Back", "返回"),
            lang.t("Open", "打开"),
        );
    }

    fn draw_settings_grid(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        top_y: f32,
        avail_h: f32,
        s: f32,
    ) {
        let lang = app.lang();
        let active = SETTINGS_CARDS[app.settings_cursor.min(SETTINGS_CARDS.len() - 1)];
        let items: Vec<(&str, &str, &str)> = SETTINGS_CARDS
            .iter()
            .map(|c| {
                (
                    c.icon_key,
                    lang.t(c.title_en, c.title_zh),
                    lang.t(c.desc_en, c.desc_zh),
                )
            })
            .collect();
        self.draw_six_card_hub(
            pal,
            w,
            top_y,
            avail_h,
            s,
            lang.t("SETTINGS", "系统设置"),
            active.icon_key,
            lang.t(active.title_en, active.title_zh),
            active.target,
            lang.t(active.desc_en, active.desc_zh),
            &items,
            app.settings_cursor,
            lang.t("Choose a group", "选择设置分类"),
            lang.t("Back", "返回"),
            lang.t("Open", "进入"),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_six_card_hub(
        &self,
        pal: &Palette,
        w: f32,
        top_y: f32,
        avail_h: f32,
        s: f32,
        eyebrow: &str,
        hero_icon: &str,
        hero_title: &str,
        hero_sub: &str,
        hero_desc: &str,
        cards: &[(&str, &str, &str)],
        cursor: usize,
        grid_hint: &str,
        back_lbl: &str,
        open_lbl: &str,
    ) {
        let pad_x = (16.0 * s).round();
        let panel_w = w - pad_x * 2.0;
        let footer_h = (36.0 * s).round();
        let hdr_h = (28.0 * s).round();
        let grid_h = (176.0 * s).round();
        let hero_h =
            (avail_h - footer_h - hdr_h - grid_h - (22.0 * s).round()).max((112.0 * s).round());

        // Upper BananaOS dark info sheet (matching shot-settings.png)
        draw_pixel_box(
            pad_x,
            top_y,
            panel_w,
            hero_h,
            pal.panel_body,
            pal.edge,
            pal.panel_band,
            pal.shade,
            (1.5 * s).max(1.0),
            true,
        );
        let ico_sz = (44.0 * s).round();
        let ix = pad_x + (18.0 * s).round();
        let iy = top_y + (16.0 * s).round();
        if let Some(&t) = self.textures.get(&format!("icon:{hero_icon}")) {
            draw_tex(t, ix, iy, ico_sz, ico_sz, Rgba::rgb(255, 255, 255));
        }
        let tx = ix + ico_sz + (16.0 * s).round();
        self.draw_text(eyebrow, tx, iy, (10.5 * s).round(), pal.muted);
        self.draw_text(
            hero_title,
            tx,
            iy + (14.0 * s).round(),
            (19.0 * s).round(),
            pal.ink,
        );
        self.draw_text(
            hero_sub,
            tx,
            iy + (38.0 * s).round(),
            (12.0 * s).round(),
            pal.accent_text(),
        );
        self.draw_wrapped(
            hero_desc,
            ix,
            iy + ico_sz + (12.0 * s).round(),
            panel_w - (36.0 * s).round(),
            (12.5 * s).round(),
            3,
            pal.muted,
        );

        // Header strip above 3x2 grid
        let hy = top_y + hero_h + (8.0 * s).round();
        draw_pixel_box(
            pad_x,
            hy,
            panel_w,
            hdr_h,
            pal.panel_body,
            pal.rule,
            pal.panel_band,
            pal.shade,
            1.0,
            false,
        );
        self.draw_text(
            eyebrow,
            pad_x + (12.0 * s).round(),
            hy + (7.0 * s).round(),
            (13.0 * s).round(),
            pal.ink,
        );
        let hw = self.measure(grid_hint, (12.0 * s).round());
        self.draw_text(
            grid_hint,
            pad_x + panel_w - hw - (12.0 * s).round(),
            hy + (7.0 * s).round(),
            (12.0 * s).round(),
            pal.muted,
        );

        // 3x2 card grid (focused card lights up in full Banana Yellow!)
        let gy = hy + hdr_h + (8.0 * s).round();
        let gap = (8.0 * s).round();
        let cw = (panel_w - gap * 2.0) / 3.0;
        let ch = (grid_h - gap) / 2.0;
        for (i, (ico, title, desc)) in cards.iter().take(6).enumerate() {
            let col = i % 3;
            let row = i / 3;
            let cx = pad_x + col as f32 * (cw + gap);
            let cy = gy + row as f32 * (ch + gap);
            let selected = i == cursor;
            if selected {
                draw_pixel_box(
                    cx,
                    cy,
                    cw,
                    ch,
                    pal.accent.base,
                    pal.edge,
                    pal.accent.light,
                    pal.shade,
                    (2.0 * s).max(1.0),
                    true,
                );
            } else {
                draw_pixel_box(
                    cx,
                    cy,
                    cw,
                    ch,
                    pal.panel_body,
                    pal.rule,
                    pal.panel_band,
                    pal.shade,
                    1.0,
                    true,
                );
            }
            let fg = if selected {
                ink_on(pal.accent.base)
            } else {
                pal.ink
            };
            let sub = if selected {
                sub_ink_on(pal.accent.base)
            } else {
                pal.muted
            };
            let cico = (28.0 * s).round();
            if let Some(&t) = self.textures.get(&format!("icon:{ico}")) {
                draw_tex(
                    t,
                    cx + (cw - cico) * 0.5,
                    cy + (10.0 * s).round(),
                    cico,
                    cico,
                    Rgba::rgb(255, 255, 255),
                );
            }
            let tfit = self.fit(title, cw - (12.0 * s).round(), (13.0 * s).round());
            self.draw_text_centered(
                &tfit,
                cx + cw * 0.5,
                cy + (14.0 * s).round() + cico,
                (13.0 * s).round(),
                fg,
            );
            let dfit = self.fit(desc, cw - (12.0 * s).round(), (10.0 * s).round());
            self.draw_text_centered(
                &dfit,
                cx + cw * 0.5,
                cy + (31.0 * s).round() + cico,
                (10.0 * s).round(),
                sub,
            );
        }

        let footer_y = top_y + avail_h - footer_h;
        self.draw_keycap_footer(
            pal,
            pad_x,
            footer_y,
            panel_w,
            s,
            &[("B", back_lbl, false), ("A", open_lbl, false)],
        );
    }

    fn draw_files(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        top_y: f32,
        avail_h: f32,
        s: f32,
    ) {
        let lang = app.lang();
        let pad_x = (16.0 * s).round();
        let panel_w = w - pad_x * 2.0;
        let footer_h = (36.0 * s).round();

        let vol_desc = app.volumes.get(app.vol_idx).map_or_else(
            || {
                lang.t("No external volume mounted", "未挂载外部存储卷")
                    .to_string()
            },
            |v| {
                format!(
                    "{} ({})  ·  {} / {}  ·  /{}",
                    v.id,
                    v.fs,
                    format_bytes(v.free_bytes),
                    format_bytes(v.total_bytes),
                    app.fs_path.join("/")
                )
            },
        );
        self.draw_list_shell(
            pal,
            pad_x,
            top_y,
            panel_w,
            avail_h - footer_h - (6.0 * s).round(),
            s,
            lang.t("External Files (fs.external)", "外部文件管理 (fs.external)"),
            &vol_desc,
            app.fs_error.as_deref(),
            app.fs_entries.len(),
            app.fs_cursor,
            lang.t("Folder is empty", "当前目录为空"),
            |i| {
                let e = &app.fs_entries[i];
                let left = if e.kind == "dir" {
                    format!("[DIR] {}", e.name)
                } else {
                    e.name.clone()
                };
                let right = if e.kind == "dir" {
                    lang.t("Folder", "目录").into()
                } else {
                    e.size.map_or_else(|| e.kind.clone(), format_bytes)
                };
                (left, right)
            },
        );
        let footer_y = top_y + avail_h - footer_h;
        self.draw_keycap_footer(
            pal,
            pad_x,
            footer_y,
            panel_w,
            s,
            &[
                ("B", lang.t("Up/Back", "上级/返回"), false),
                ("A", lang.t("Open/.gzl", "打开/安装"), false),
                ("Y", lang.t("Mkdir", "新建目录"), false),
                ("X", lang.t("Delete/Inst", "删除/安装"), false),
            ],
        );
    }

    fn draw_saves(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        top_y: f32,
        avail_h: f32,
        s: f32,
    ) {
        let lang = app.lang();
        let pad_x = (16.0 * s).round();
        let panel_w = w - pad_x * 2.0;
        let footer_h = (36.0 * s).round();
        let total: u64 = app.saves.iter().map(|e| e.bytes).sum();
        let sub = format!(
            "{} {}  ·  {}",
            app.saves.len(),
            lang.t("apps", "款应用"),
            format_bytes(total)
        );
        self.draw_list_shell(
            pal,
            pad_x,
            top_y,
            panel_w,
            avail_h - footer_h - (6.0 * s).round(),
            s,
            lang.t("Save Vault (saves.manage)", "存档保险箱 (saves.manage)"),
            &sub,
            app.saves_error.as_deref(),
            app.saves.len(),
            app.saves_cursor,
            lang.t("No saves found in this profile", "当前档案暂无存档"),
            |i| {
                let e = &app.saves[i];
                (
                    e.name.clone(),
                    format!("{} ({} files)", format_bytes(e.bytes), e.files),
                )
            },
        );
        let footer_y = top_y + avail_h - footer_h;
        self.draw_keycap_footer(
            pal,
            pad_x,
            footer_y,
            panel_w,
            s,
            &[
                ("B", lang.t("Back", "返回"), false),
                ("A", lang.t("Backup zip", "备份至 /home"), false),
                ("X", lang.t("Restore", "恢复备份"), false),
                ("Y", lang.t("Clear", "清空存档"), false),
            ],
        );
    }

    fn draw_storage(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        top_y: f32,
        avail_h: f32,
        s: f32,
    ) {
        let lang = app.lang();
        let pad_x = (16.0 * s).round();
        let panel_w = w - pad_x * 2.0;
        let footer_h = (36.0 * s).round();
        let sub = app.storage.as_ref().map_or_else(
            || lang.t("Storage unavailable", "无法读取存储").into(),
            |st| {
                let used = st.data_total.saturating_sub(st.data_free);
                format!(
                    "{} {} / {}  ·  {} {}",
                    lang.t("Used", "已用"),
                    format_bytes(used),
                    format_bytes(st.data_total),
                    st.runtimes.len(),
                    lang.t("runtimes", "个运行时")
                )
            },
        );
        let app_count = app.storage.as_ref().map_or(0, |st| st.apps.len());
        self.draw_list_shell(
            pal,
            pad_x,
            top_y,
            panel_w,
            avail_h - footer_h - (6.0 * s).round(),
            s,
            lang.t(
                "Storage & Packages (packages.manage)",
                "存储与包管理 (packages.manage)",
            ),
            &sub,
            app.storage_error.as_deref(),
            app_count,
            app.storage_cursor,
            lang.t("No installed apps reported", "暂无已安装应用"),
            |i| {
                let (id, bytes) = &app.storage.as_ref().unwrap().apps[i];
                let name = app
                    .apps
                    .iter()
                    .find(|a| a.id == *id)
                    .map(|a| a.display_name(lang).to_string())
                    .unwrap_or_else(|| id.clone());
                (name, format_bytes(*bytes))
            },
        );
        let footer_y = top_y + avail_h - footer_h;
        self.draw_keycap_footer(
            pal,
            pad_x,
            footer_y,
            panel_w,
            s,
            &[
                ("B", lang.t("Back", "返回"), false),
                ("X", lang.t("Uninstall", "卸载应用"), false),
                ("Y", lang.t("System Storage", "系统存储页"), false),
            ],
        );
    }

    fn draw_downloads(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        top_y: f32,
        avail_h: f32,
        s: f32,
    ) {
        let lang = app.lang();
        let pad_x = (16.0 * s).round();
        let panel_w = w - pad_x * 2.0;
        let footer_h = (36.0 * s).round();
        let sub = format!(
            "{} {}",
            app.downloads.len(),
            lang.t("jobs in queue", "个队列任务")
        );
        self.draw_list_shell(
            pal,
            pad_x,
            top_y,
            panel_w,
            avail_h - footer_h - (6.0 * s).round(),
            s,
            lang.t("Store Downloads", "商店下载队列"),
            &sub,
            None,
            app.downloads.len(),
            app.downloads_cursor,
            lang.t("No active downloads", "当前没有下载任务"),
            |i| {
                let j = &app.downloads[i];
                let right = if let Some(raw_pct) = j.done.saturating_mul(100).checked_div(j.total) {
                    let pct = raw_pct.min(100);
                    format!("{} {pct}%", j.stage.as_deref().unwrap_or("downloading"))
                } else {
                    j.stage.clone().unwrap_or_else(|| {
                        if j.active {
                            "active".into()
                        } else {
                            "queued".into()
                        }
                    })
                };
                (j.name.clone(), right)
            },
        );
        let footer_y = top_y + avail_h - footer_h;
        self.draw_keycap_footer(
            pal,
            pad_x,
            footer_y,
            panel_w,
            s,
            &[
                ("B", lang.t("Back", "返回"), false),
                ("X", lang.t("Cancel Job", "取消下载"), false),
                ("Y", lang.t("Store Updates", "商店更新"), false),
            ],
        );
    }

    fn draw_now_playing(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        top_y: f32,
        avail_h: f32,
        s: f32,
    ) {
        let lang = app.lang();
        let pad_x = (16.0 * s).round();
        let panel_w = w - pad_x * 2.0;
        let footer_h = (36.0 * s).round();
        let card_h = avail_h - footer_h - (8.0 * s).round();

        draw_hero_sheet(
            pad_x,
            top_y,
            panel_w,
            card_h,
            pal.sheet_fill(Rgba::hex(0x7a5ce0)),
            pal,
            s,
        );

        if let Some(np) = &app.status.now_playing {
            let cx = w * 0.5;
            let mut y = top_y + (28.0 * s).round();
            if let Some(&mico) = self.textures.get("icon:music") {
                let sz = (52.0 * s).round();
                draw_icon_badge(cx - sz * 0.5, y, sz, pal, s);
                draw_tex(
                    mico,
                    cx - sz * 0.34,
                    y + sz * 0.16,
                    sz * 0.68,
                    sz * 0.68,
                    Rgba::rgb(255, 255, 255),
                );
                y += sz + (18.0 * s).round();
            }
            let status_tag = if np.playing {
                lang.t("PLAYING IN BACKGROUND", "正在后台播放")
            } else {
                lang.t("PAUSED", "已暂停")
            };
            self.draw_text_centered(status_tag, cx, y, (11.5 * s).round(), pal.accent.base);
            y += (20.0 * s).round();
            let tfit = self.fit(&np.title, panel_w - (40.0 * s).round(), (22.0 * s).round());
            self.draw_text_centered(&tfit, cx, y, (22.0 * s).round(), pal.ink);
            y += (28.0 * s).round();
            let sub = if np.album.is_empty() {
                np.subtitle.clone()
            } else {
                format!("{}  ·  {}", np.subtitle, np.album)
            };
            self.draw_text_centered(
                &self.fit(&sub, panel_w - (40.0 * s).round(), (13.5 * s).round()),
                cx,
                y,
                (13.5 * s).round(),
                pal.muted,
            );
            y += (32.0 * s).round();

            // Music volume meter
            let bar_w = (260.0 * s).min(panel_w - (80.0 * s).round());
            let bar_x = cx - bar_w * 0.5;
            self.draw_text_centered(
                &format!(
                    "{} {}%",
                    lang.t("Music Volume (Up/Down)", "音乐音量 (上下键)"),
                    np.music_volume
                ),
                cx,
                y,
                (12.0 * s).round(),
                pal.ink,
            );
            y += (18.0 * s).round();
            draw_meter(
                bar_x,
                y,
                bar_w,
                (12.0 * s).round(),
                np.music_volume as f32 / 100.0,
                pal,
            );
        } else {
            self.draw_text_centered(
                lang.t(
                    "Nothing is playing in the background",
                    "当前没有后台播放的媒体",
                ),
                w * 0.5,
                top_y + card_h * 0.45,
                (16.0 * s).round(),
                pal.ink,
            );
            self.draw_text_centered(
                lang.t(
                    "Send an audio app like Gizlet Live to background via FN menu",
                    "在支持后台音频的应用中按 FN 选择后台播放",
                ),
                w * 0.5,
                top_y + card_h * 0.45 + (26.0 * s).round(),
                (12.5 * s).round(),
                pal.muted,
            );
        }

        let footer_y = top_y + avail_h - footer_h;
        self.draw_keycap_footer(
            pal,
            pad_x,
            footer_y,
            panel_w,
            s,
            &[
                ("B", lang.t("Back", "返回"), false),
                ("A", lang.t("Play/Pause", "播放/暂停"), false),
                ("L/R", lang.t("Prev/Next", "切歌"), false),
                ("X", lang.t("Open App", "切回应用"), false),
            ],
        );
    }

    fn draw_about(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        top_y: f32,
        avail_h: f32,
        s: f32,
    ) {
        let lang = app.lang();
        let pad_x = (16.0 * s).round();
        let panel_w = w - pad_x * 2.0;
        let footer_h = (36.0 * s).round();

        // Tab strip (Overview & QR | Licenses & Credits)
        let tab_h = (30.0 * s).round();
        let half_w = (panel_w - (8.0 * s).round()) * 0.5;
        let tabs = [
            lang.t("1. BananaOS Style & Website", "1. BananaOS 介绍与官网"),
            lang.t("2. Open-Source Licenses & Credits", "2. 开源许可与素材致谢"),
        ];
        for (ti, label) in tabs.iter().enumerate() {
            let tx = pad_x + ti as f32 * (half_w + (8.0 * s).round());
            let active = ti == app.about_tab;
            if active {
                draw_pixel_box(
                    tx,
                    top_y,
                    half_w,
                    tab_h,
                    pal.accent.base,
                    pal.edge,
                    pal.accent.light,
                    pal.shade,
                    (1.5 * s).max(1.0),
                    false,
                );
                self.draw_text_centered(
                    label,
                    tx + half_w * 0.5,
                    top_y + (8.0 * s).round(),
                    (13.0 * s).round(),
                    ink_on(pal.accent.base),
                );
            } else {
                draw_pixel_box(
                    tx,
                    top_y,
                    half_w,
                    tab_h,
                    pal.panel_body,
                    pal.rule,
                    pal.panel_band,
                    pal.shade,
                    1.0,
                    false,
                );
                self.draw_text_centered(
                    label,
                    tx + half_w * 0.5,
                    top_y + (8.0 * s).round(),
                    (13.0 * s).round(),
                    pal.muted,
                );
            }
        }

        let body_y = top_y + tab_h + (8.0 * s).round();
        let body_h = avail_h - tab_h - footer_h - (16.0 * s).round();
        draw_hero_sheet(
            pad_x,
            body_y,
            panel_w,
            body_h,
            pal.sheet_fill(Rgba::hex(0xf0b429)),
            pal,
            s,
        );

        if app.about_tab == 0 {
            let qr_box = (body_h - (54.0 * s).round()).clamp(112.0 * s, 180.0 * s);
            let qr_x = pad_x + panel_w - qr_box - (20.0 * s).round();
            let qr_y = body_y + (20.0 * s).round();
            let text_x = pad_x + (20.0 * s).round();
            let text_w = qr_x - text_x - (18.0 * s).round();

            let mut y = body_y + (18.0 * s).round();
            if let Some(&bico) = self.textures.get("chrome:banana-32") {
                let sz = (32.0 * s).round();
                draw_tex(bico, text_x, y, sz, sz, Rgba::rgb(255, 255, 255));
                self.draw_text(
                    "BANANA STYLE",
                    text_x + sz + (10.0 * s).round(),
                    y + (2.0 * s).round(),
                    (18.0 * s).round(),
                    pal.accent.base,
                );
                self.draw_text(
                    lang.t(
                        "Gizlet OS Custom Launcher Example",
                        "Gizlet OS 官方自定义启动器示例",
                    ),
                    text_x + sz + (10.0 * s).round(),
                    y + (22.0 * s).round(),
                    (11.5 * s).round(),
                    pal.muted,
                );
                y += sz + (14.0 * s).round();
            }

            let intro = lang.t(
                "This launcher is an official full-featured example of a custom home screen for Gizlet OS, inspired by BananaOS (BananaLinux) — a lightweight Linux firmware with a pixel-art menu for dual-screen handhelds.",
                "本启动器是 Gizlet OS 自定义主屏启动器的完整官方示例，界面风格与像素素材致敬并依开源协议复用自 BananaOS（BananaLinux）—— 一款为双屏掌机打造的轻量像素风 Linux 系统。",
            );
            y += self.draw_wrapped(intro, text_x, y, text_w, (12.5 * s).round(), 5, pal.ink)
                + (10.0 * s).round();

            let cap = lang.t(
                "Demonstrates all 8 Gizlet host proxy permissions: apps, status, system pages, device controls, external files, saves, packages, plus public Store API & background audio.",
                "完整演示 Gizlet OS 全部 8 项宿主代理权限：应用列表与启动、设备状态、系统页跳转、音量亮度与后台媒体、外部文件、存档保险箱、存储与包管理，以及商店目录与后台音频协作。",
            );
            y += self.draw_wrapped(cap, text_x, y, text_w, (11.5 * s).round(), 4, pal.muted)
                + (12.0 * s).round();

            // Links box
            let link_h = (50.0 * s).round();
            if y + link_h < body_y + body_h - (8.0 * s).round() {
                draw_pixel_box(
                    text_x,
                    y,
                    text_w,
                    link_h,
                    pal.panel_body,
                    pal.edge,
                    pal.panel_band,
                    pal.shade,
                    1.0,
                    false,
                );
                self.draw_text(
                    &format!("WEB  {}", BANANA_WEBSITE),
                    text_x + (10.0 * s).round(),
                    y + (8.0 * s).round(),
                    (12.0 * s).round(),
                    pal.accent.base,
                );
                let gh = self.fit(
                    &format!("SRC  {}", BANANA_GITHUB),
                    text_w - (20.0 * s).round(),
                    (11.0 * s).round(),
                );
                self.draw_text(
                    &gh,
                    text_x + (10.0 * s).round(),
                    y + (28.0 * s).round(),
                    (11.0 * s).round(),
                    pal.ink,
                );
            }

            // Crisp scannable pixel QR code
            let qr = if app.about_qr_github {
                app.qr_github.as_ref()
            } else {
                app.qr_website.as_ref()
            };
            if let Some(matrix) = qr {
                draw_qr_card(qr_x, qr_y, qr_box, matrix, pal);
                let qlbl = if app.about_qr_github {
                    lang.t("Scan: GitHub Repo", "扫码：GitHub 源码")
                } else {
                    lang.t("Scan: bananaos-cfw.dev", "扫码：BananaOS 官网")
                };
                self.draw_text_centered(
                    qlbl,
                    qr_x + qr_box * 0.5,
                    qr_y + qr_box + (8.0 * s).round(),
                    (11.0 * s).round(),
                    pal.ink,
                );
                self.draw_text_centered(
                    lang.t("Press X to switch QR", "按 X 切换二维码"),
                    qr_x + qr_box * 0.5,
                    qr_y + qr_box + (22.0 * s).round(),
                    (10.0 * s).round(),
                    pal.muted,
                );
            }
        } else {
            let x = pad_x + (20.0 * s).round();
            let cw = panel_w - (40.0 * s).round();
            let mut y = body_y + (16.0 * s).round();
            self.draw_text(
                lang.t(
                    "OPEN-SOURCE ATTRIBUTION & LICENSES",
                    "开源许可与第三方素材声明",
                ),
                x,
                y,
                (15.0 * s).round(),
                pal.accent.base,
            );
            y += (24.0 * s).round();

            let rows = [
                (
                    "BananaOS / BananaLinux (JorreFog & contributors)",
                    "MIT License",
                    "Palette, brand sprites, layout motif (github.com/Bananalinux/BananaLinux)",
                ),
                (
                    "ROCKNIXDS Pixel UI Assets & SFX",
                    "MIT License",
                    "UI chrome sprites, 7 pixel WAV sound effects, gen_icons.py icons",
                ),
                (
                    "Pixelify Sans (Regular & Medium)",
                    "SIL OFL 1.1",
                    "Latin & numeric pixel typeface (bundled with OFL-1.1 notice)",
                ),
                (
                    "Fusion Pixel Font 12px Proportional",
                    "SIL OFL 1.1",
                    "CJK pixel typeface by TakWolf (Ark Pixel, Cubic 11, Galmuri)",
                ),
                (
                    "Canvas Console Icons (Siddy212)",
                    "CC0 1.0",
                    "Platform shelf icons (NES, SNES, GB, GBA, PSP, PSX, N64, etc.)",
                ),
                (
                    "Gizlet Banana Style Launcher",
                    "MIT License",
                    "Official Gizlet OS custom launcher example (github.com/gizlet/banana-linux-style-launcher)",
                ),
            ];
            let row_h = ((body_h - (54.0 * s).round()) / rows.len() as f32).min(46.0 * s);
            for (name, lic, detail) in rows {
                draw_pixel_box(
                    x,
                    y,
                    cw,
                    row_h - (5.0 * s).round(),
                    pal.panel_body,
                    pal.rule,
                    pal.panel_band,
                    pal.shade,
                    1.0,
                    false,
                );
                self.draw_text(
                    &self.fit(name, cw * 0.72, (12.5 * s).round()),
                    x + (10.0 * s).round(),
                    y + (5.0 * s).round(),
                    (12.5 * s).round(),
                    pal.ink,
                );
                let lw = self.measure(lic, (11.0 * s).round());
                self.draw_text(
                    lic,
                    x + cw - lw - (10.0 * s).round(),
                    y + (6.0 * s).round(),
                    (11.0 * s).round(),
                    pal.accent.base,
                );
                self.draw_text(
                    &self.fit(detail, cw - (20.0 * s).round(), (10.5 * s).round()),
                    x + (10.0 * s).round(),
                    y + (21.0 * s).round(),
                    (10.5 * s).round(),
                    pal.muted,
                );
                y += row_h;
            }
        }

        let footer_y = top_y + avail_h - footer_h;
        self.draw_keycap_footer(
            pal,
            pad_x,
            footer_y,
            panel_w,
            s,
            &[
                ("B", lang.t("Back", "返回"), false),
                ("L/R", lang.t("Switch Tab", "切换页签"), false),
                ("X", lang.t("Toggle QR", "切换二维码"), false),
            ],
        );
    }

    fn draw_welcome_modal(&self, app: &LauncherApp, pal: &Palette, w: f32, h: f32, s: f32) {
        let lang = app.lang();
        draw_rect(0.0, 0.0, w, h, pal.modal_scrim);

        let mw = (w - (48.0 * s).round()).min(560.0 * s);
        let mh = (h - (60.0 * s).round()).min(360.0 * s);
        let mx = (w - mw) * 0.5;
        let my = (h - mh) * 0.5;
        draw_pixel_box(
            mx,
            my,
            mw,
            mh,
            pal.panel_body,
            pal.accent.base,
            pal.panel_band,
            pal.shade,
            (2.0 * s).max(1.0),
            true,
        );

        let pad = (18.0 * s).round();
        let qr_sz = (128.0 * s).min(mh * 0.44);
        let qr_x = mx + mw - pad - qr_sz;
        let qr_y = my + (64.0 * s).round();

        // Title bar inside welcome modal
        if let Some(&bico) = self.textures.get("chrome:banana-32") {
            let sz = (32.0 * s).round();
            draw_tex(bico, mx + pad, my + pad, sz, sz, Rgba::rgb(255, 255, 255));
            self.draw_text(
                lang.t("WELCOME TO BANANA STYLE LAUNCHER", "欢迎使用香蕉像素启动器"),
                mx + pad + sz + (10.0 * s).round(),
                my + pad + (2.0 * s).round(),
                (16.0 * s).round(),
                pal.accent.base,
            );
            self.draw_text(
                lang.t(
                    "Gizlet OS Official Custom Launcher Example",
                    "Gizlet OS 自定义主屏启动器官方示例",
                ),
                mx + pad + sz + (10.0 * s).round(),
                my + pad + (21.0 * s).round(),
                (11.5 * s).round(),
                pal.muted,
            );
        }
        draw_rect(
            mx + pad,
            my + (56.0 * s).round(),
            mw - pad * 2.0,
            1.0,
            pal.rule,
        );

        let text_w = qr_x - (mx + pad) - (16.0 * s).round();
        let mut y = my + (68.0 * s).round();
        let body = lang.t(
            "Inspired by BananaOS (BananaLinux) — a crisp pixel-art Linux firmware for handhelds. Curated MIT, SIL OFL 1.1 & CC0 assets are reused with full attribution.",
            "本启动器致敬开源项目 BananaOS（BananaLinux），完整遵循 MIT / SIL OFL 1.1 / CC0 许可复用其像素界面配色、字体、图标与音效，并全面接入 Gizlet OS 宿主代理能力。",
        );
        y += self.draw_wrapped(body, mx + pad, y, text_w, (12.5 * s).round(), 6, pal.ink)
            + (12.0 * s).round();

        let link_box_h = (48.0 * s).round();
        draw_pixel_box(
            mx + pad,
            y,
            text_w,
            link_box_h,
            pal.track_bg,
            pal.rule,
            pal.track_hi,
            pal.shade,
            1.0,
            false,
        );
        self.draw_text(
            &format!("WEB  {}", BANANA_WEBSITE),
            mx + pad + (8.0 * s).round(),
            y + (7.0 * s).round(),
            (12.0 * s).round(),
            pal.accent.base,
        );
        self.draw_text(
            &self.fit(
                &format!("GIT  {}", BANANA_GITHUB),
                text_w - (16.0 * s).round(),
                (11.0 * s).round(),
            ),
            mx + pad + (8.0 * s).round(),
            y + (26.0 * s).round(),
            (11.0 * s).round(),
            pal.ink,
        );

        let qr = if app.about_qr_github {
            app.qr_github.as_ref()
        } else {
            app.qr_website.as_ref()
        };
        if let Some(m) = qr {
            draw_qr_card(qr_x, qr_y, qr_sz, m, pal);
            let lbl = if app.about_qr_github {
                "GitHub"
            } else {
                "bananaos-cfw.dev"
            };
            self.draw_text_centered(
                lbl,
                qr_x + qr_sz * 0.5,
                qr_y + qr_sz + (7.0 * s).round(),
                (10.5 * s).round(),
                pal.muted,
            );
        }

        // Bottom CTA row
        let cta_y = my + mh - (42.0 * s).round();
        self.draw_keycap_footer(
            pal,
            mx + pad,
            cta_y,
            mw - pad * 2.0,
            s,
            &[
                ("A", lang.t("Start Launcher", "进入启动器"), false),
                ("X", lang.t("About & Credits", "查看完整致谢"), false),
                ("Y", lang.t("Switch QR", "切换二维码"), false),
            ],
        );
    }

    fn draw_quick_menu_modal(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        h: f32,
        s: f32,
        cursor: usize,
    ) {
        let lang = app.lang();
        draw_rect(0.0, 0.0, w, h, pal.modal_scrim);

        let mw = (w - (64.0 * s).round()).min(440.0 * s);
        let mh = (h - (44.0 * s).round()).min(410.0 * s);
        let mx = (w - mw) * 0.5;
        let my = (h - mh) * 0.5;
        draw_pixel_box(
            mx,
            my,
            mw,
            mh,
            pal.panel_body,
            pal.edge,
            pal.panel_band,
            pal.shade,
            (2.0 * s).max(1.0),
            true,
        );

        let pad = (14.0 * s).round();
        self.draw_text(
            lang.t("QUICK MENU & CONTROLS", "快捷控制与菜单"),
            mx + pad,
            my + (12.0 * s).round(),
            (15.5 * s).round(),
            pal.accent.base,
        );
        let prof = &app.host.hello().profile.name;
        let pw = self.measure(prof, (12.0 * s).round());
        self.draw_text(
            prof,
            mx + mw - pad - pw,
            my + (14.0 * s).round(),
            (12.0 * s).round(),
            pal.muted,
        );
        draw_rect(
            mx + pad,
            my + (36.0 * s).round(),
            mw - pad * 2.0,
            1.0,
            pal.rule,
        );

        let items = app.quick_items();
        let list_y = my + (42.0 * s).round();
        let list_h = mh - (84.0 * s).round();
        let row_h = (30.0 * s).round();
        let max_rows = (list_h / row_h).floor().max(1.0) as usize;
        let start = if cursor >= max_rows {
            cursor + 1 - max_rows
        } else {
            0
        };

        for (vi, &item) in items.iter().skip(start).take(max_rows).enumerate() {
            let abs_i = start + vi;
            let ry = list_y + vi as f32 * row_h;
            let selected = abs_i == cursor;
            if selected {
                draw_pixel_box(
                    mx + (8.0 * s).round(),
                    ry,
                    mw - (16.0 * s).round(),
                    row_h - (2.0 * s).round(),
                    pal.accent.base,
                    pal.edge,
                    pal.accent.light,
                    pal.shade,
                    1.0,
                    false,
                );
            }
            let fg = if selected {
                ink_on(pal.accent.base)
            } else {
                pal.ink
            };
            let val_fg = if selected {
                sub_ink_on(pal.accent.base)
            } else {
                pal.accent.base
            };
            let (label, value): (String, String) = match item {
                QuickItem::Volume => (
                    lang.t("Volume", "系统音量").into(),
                    if app.status.muted {
                        lang.t("MUTED", "已静音").into()
                    } else {
                        format!("< {}% >", app.status.volume)
                    },
                ),
                QuickItem::Brightness => (
                    lang.t("Brightness", "屏幕亮度").into(),
                    format!("< {}% >", app.status.brightness),
                ),
                QuickItem::Theme => (
                    lang.t("Theme", "像素主题").into(),
                    match app.saved.theme {
                        ThemeMode::Dark => lang.t("< Dark >", "< 暗色 >").into(),
                        ThemeMode::Light => lang.t("< Light >", "< 浅色 >").into(),
                    },
                ),
                QuickItem::Accent => (
                    lang.t("Accent Color", "强调色").into(),
                    format!("< {:?} >", app.saved.accent),
                ),
                QuickItem::Language => (
                    lang.t("Language", "界面语言").into(),
                    format!("< {:?} >", app.saved.lang),
                ),
                QuickItem::Sounds => (
                    lang.t("Menu Sounds", "菜单音效").into(),
                    format!("< {:?} >", app.saved.sounds),
                ),
                QuickItem::OpenStore => (
                    lang.t("Gizlet Store", "打开 Gizlet 商店").into(),
                    "→".into(),
                ),
                QuickItem::SettingsGrid => (
                    lang.t("System Settings", "系统设置六宫格").into(),
                    "→".into(),
                ),
                QuickItem::DeviceTools => (
                    lang.t("Device Tools (Files / Saves)", "设备工具（文件/存档/存储）")
                        .into(),
                    "→".into(),
                ),
                QuickItem::Profiles => {
                    (lang.t("Switch Profile", "切换用户档案").into(), "→".into())
                }
                QuickItem::Sleep => (lang.t("Sleep Handheld", "立即休眠").into(), "→".into()),
                QuickItem::PowerMenu => (lang.t("Power Options", "电源选项").into(), "→".into()),
                QuickItem::SystemHome => (
                    lang.t("Return to System Home", "返回系统默认主屏").into(),
                    "→".into(),
                ),
                QuickItem::AboutBanana => (
                    lang.t("About BananaOS & Credits", "关于 BananaOS 与致谢")
                        .into(),
                    "→".into(),
                ),
            };
            self.draw_text(
                &label,
                mx + (16.0 * s).round(),
                ry + (6.0 * s).round(),
                (13.0 * s).round(),
                fg,
            );
            let vw = self.measure(&value, (12.5 * s).round());
            self.draw_text(
                &value,
                mx + mw - (16.0 * s).round() - vw,
                ry + (6.5 * s).round(),
                (12.5 * s).round(),
                val_fg,
            );
        }

        let fy = my + mh - (36.0 * s).round();
        self.draw_keycap_footer(
            pal,
            mx + pad,
            fy,
            mw - pad * 2.0,
            s,
            &[
                ("B", lang.t("Close", "关闭"), false),
                ("L/R", lang.t("Adjust", "调节"), false),
                ("A", lang.t("Select", "确认"), false),
            ],
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_app_options_modal(
        &self,
        app: &LauncherApp,
        pal: &Palette,
        w: f32,
        h: f32,
        s: f32,
        app_idx: usize,
        cursor: usize,
    ) {
        let lang = app.lang();
        let Some(item) = app.apps.get(app_idx) else {
            return;
        };
        let opts = app.app_options(app_idx);
        draw_rect(0.0, 0.0, w, h, pal.modal_scrim);

        let mw = (w - (80.0 * s).round()).min(380.0 * s);
        let row_h = (32.0 * s).round();
        let mh = (94.0 * s).round() + opts.len() as f32 * row_h;
        let mx = (w - mw) * 0.5;
        let my = (h - mh) * 0.5;
        draw_pixel_box(
            mx,
            my,
            mw,
            mh,
            pal.panel_body,
            pal.edge,
            pal.panel_band,
            pal.shade,
            (2.0 * s).max(1.0),
            true,
        );

        let pad = (14.0 * s).round();
        let title = self.fit(item.display_name(lang), mw - pad * 2.0, (15.5 * s).round());
        self.draw_text(
            &title,
            mx + pad,
            my + (12.0 * s).round(),
            (15.5 * s).round(),
            pal.accent.base,
        );
        self.draw_text(
            &item.id,
            mx + pad,
            my + (31.0 * s).round(),
            (10.5 * s).round(),
            pal.muted,
        );
        draw_rect(
            mx + pad,
            my + (48.0 * s).round(),
            mw - pad * 2.0,
            1.0,
            pal.rule,
        );

        let is_fav = app.saved.favorites.contains(&item.id);
        let list_y = my + (54.0 * s).round();
        for (i, &opt) in opts.iter().enumerate() {
            let ry = list_y + i as f32 * row_h;
            let selected = i == cursor;
            if selected {
                draw_pixel_box(
                    mx + (8.0 * s).round(),
                    ry,
                    mw - (16.0 * s).round(),
                    row_h - (3.0 * s).round(),
                    pal.accent.base,
                    pal.edge,
                    pal.accent.light,
                    pal.shade,
                    1.0,
                    false,
                );
            }
            let fg = if selected {
                ink_on(pal.accent.base)
            } else {
                pal.ink
            };
            let label = match opt {
                AppOption::LaunchOrResume => lang.t("Launch / Resume", "启动 / 继续"),
                AppOption::ToggleFavorite => {
                    if is_fav {
                        lang.t("Remove from Favorites", "取消收藏")
                    } else {
                        lang.t("Add to Favorites", "加入收藏夹")
                    }
                }
                AppOption::SystemDetail => lang.t("App Details & Permissions", "应用详情与权限"),
                AppOption::CheckUpdates => lang.t("Update in Gizlet Store", "前往商店更新"),
                AppOption::ExportSaves => lang.t("Backup Saves to /home", "备份存档至 /home"),
                AppOption::ClearSaves => lang.t("Clear Saves (Confirm)", "清空存档（需确认）"),
                AppOption::Uninstall => lang.t("Uninstall App (Confirm)", "卸载应用（需确认）"),
            };
            self.draw_text(
                label,
                mx + (16.0 * s).round(),
                ry + (7.0 * s).round(),
                (13.5 * s).round(),
                fg,
            );
        }

        self.draw_keycap_footer(
            pal,
            mx + pad,
            my + mh - (34.0 * s).round(),
            mw - pad * 2.0,
            s,
            &[
                ("B", lang.t("Cancel", "取消"), false),
                ("A", lang.t("Confirm", "确定"), false),
            ],
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_list_shell<F>(
        &self,
        pal: &Palette,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        s: f32,
        title: &str,
        subtitle: &str,
        error: Option<&str>,
        count: usize,
        cursor: usize,
        empty_msg: &str,
        row_fn: F,
    ) where
        F: Fn(usize) -> (String, String),
    {
        let hdr_h = (46.0 * s).round();
        draw_pixel_box(
            x,
            y,
            w,
            hdr_h,
            pal.panel_body,
            pal.edge,
            pal.panel_band,
            pal.shade,
            (1.5 * s).max(1.0),
            true,
        );
        self.draw_text(
            title,
            x + (12.0 * s).round(),
            y + (7.0 * s).round(),
            (15.5 * s).round(),
            pal.accent.base,
        );
        self.draw_text(
            &self.fit(subtitle, w - (24.0 * s).round(), (11.5 * s).round()),
            x + (12.0 * s).round(),
            y + (26.0 * s).round(),
            (11.5 * s).round(),
            pal.muted,
        );

        let body_y = y + hdr_h + (8.0 * s).round();
        let body_h = h - hdr_h - (8.0 * s).round();
        draw_pixel_box(
            x,
            body_y,
            w,
            body_h,
            pal.panel_body,
            pal.edge,
            pal.panel_band,
            pal.shade,
            (1.5 * s).max(1.0),
            true,
        );

        if let Some(err) = error {
            self.draw_wrapped(
                err,
                x + (20.0 * s).round(),
                body_y + (28.0 * s).round(),
                w - (40.0 * s).round(),
                (14.0 * s).round(),
                4,
                pal.red,
            );
            return;
        }
        if count == 0 {
            self.draw_text_centered(
                empty_msg,
                x + w * 0.5,
                body_y + body_h * 0.45,
                (15.0 * s).round(),
                pal.muted,
            );
            return;
        }

        let row_h = (34.0 * s).round();
        let max_rows = ((body_h - (12.0 * s).round()) / row_h).floor().max(1.0) as usize;
        let start = if cursor >= max_rows {
            cursor + 1 - max_rows
        } else {
            0
        };
        for vi in 0..max_rows.min(count - start) {
            let i = start + vi;
            let ry = body_y + (6.0 * s).round() + vi as f32 * row_h;
            let selected = i == cursor;
            if selected {
                draw_pixel_box(
                    x + (6.0 * s).round(),
                    ry,
                    w - (12.0 * s).round(),
                    row_h - (3.0 * s).round(),
                    pal.accent.base,
                    pal.edge,
                    pal.accent.light,
                    pal.shade,
                    1.0,
                    false,
                );
            }
            let fg = if selected {
                ink_on(pal.accent.base)
            } else {
                pal.ink
            };
            let sub = if selected {
                sub_ink_on(pal.accent.base)
            } else {
                pal.muted
            };
            let (left, right) = row_fn(i);
            let rw = self.measure(&right, (12.0 * s).round());
            let lfit = self.fit(&left, w - rw - (40.0 * s).round(), (13.5 * s).round());
            self.draw_text(
                &lfit,
                x + (14.0 * s).round(),
                ry + (8.0 * s).round(),
                (13.5 * s).round(),
                fg,
            );
            self.draw_text(
                &right,
                x + w - rw - (14.0 * s).round(),
                ry + (9.0 * s).round(),
                (12.0 * s).round(),
                sub,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_lr_header(
        &self,
        pal: &Palette,
        x: f32,
        y: f32,
        w: f32,
        prev: &str,
        next: &str,
        s: f32,
    ) {
        let cap_sz = (15.0 * s).round();
        let txt_sz = (12.5 * s).round();
        if !prev.is_empty() {
            draw_mini_keycap(x, y, cap_sz, cap_sz, pal);
            self.draw_text_centered(
                "L",
                x + cap_sz * 0.5,
                y + (1.5 * s).round(),
                (11.0 * s).round(),
                pal.kbd_ink,
            );
            let pfit = self.fit(prev, w * 0.36, txt_sz);
            self.draw_text(
                &pfit,
                x + cap_sz + (6.0 * s).round(),
                y + (1.0 * s).round(),
                txt_sz,
                pal.ink,
            );
        }
        // Center hairline handle like BananaOS
        draw_rect(
            x + w * 0.5 - (18.0 * s).round(),
            y + cap_sz * 0.5,
            (36.0 * s).round(),
            (2.0 * s).max(1.0),
            pal.rule,
        );
        if !next.is_empty() {
            let nfit = self.fit(next, w * 0.36, txt_sz);
            let nw = self.measure(&nfit, txt_sz);
            let rx = x + w - cap_sz;
            draw_mini_keycap(rx, y, cap_sz, cap_sz, pal);
            self.draw_text_centered(
                "R",
                rx + cap_sz * 0.5,
                y + (1.5 * s).round(),
                (11.0 * s).round(),
                pal.kbd_ink,
            );
            self.draw_text(
                &nfit,
                rx - nw - (6.0 * s).round(),
                y + (1.0 * s).round(),
                txt_sz,
                pal.ink,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_speech_bubble(
        &self,
        pal: &Palette,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        title: &str,
        subtitle: &str,
        s: f32,
    ) {
        draw_pixel_box(
            x,
            y,
            w,
            h,
            pal.bubble_body,
            pal.edge,
            pal.bubble_band,
            pal.shade,
            (1.5 * s).max(1.0),
            true,
        );
        // Centered downward pointer triangle connecting bubble to the focused yellow slot!
        let cx = x + w * 0.5;
        let tri = (7.0 * s).round();
        unsafe {
            rl::DrawTriangle(
                rl::Vector2 {
                    x: cx - tri,
                    y: y + h - 1.0,
                },
                rl::Vector2 {
                    x: cx,
                    y: y + h + tri,
                },
                rl::Vector2 {
                    x: cx + tri,
                    y: y + h - 1.0,
                },
                pal.edge.to_rl(),
            );
            rl::DrawTriangle(
                rl::Vector2 {
                    x: cx - tri + 2.0,
                    y: y + h - 2.0,
                },
                rl::Vector2 {
                    x: cx,
                    y: y + h + tri - 2.5,
                },
                rl::Vector2 {
                    x: cx + tri - 2.0,
                    y: y + h - 2.0,
                },
                pal.bubble_body.to_rl(),
            );
        }
        let tfit = self.fit(title, w - (24.0 * s).round(), (18.0 * s).round());
        let sfit = self.fit(subtitle, w - (24.0 * s).round(), (11.5 * s).round());
        self.draw_text_centered(
            &tfit,
            cx,
            y + (8.0 * s).round(),
            (18.0 * s).round(),
            pal.ink,
        );
        self.draw_text_centered(
            &sfit,
            cx,
            y + (31.0 * s).round(),
            (11.5 * s).round(),
            pal.muted,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slot_carousel<F>(
        &self,
        pal: &Palette,
        w: f32,
        y: f32,
        s: f32,
        count: usize,
        focused: usize,
        scroll: f32,
        start_label: &str,
        draw_item: F,
    ) where
        F: Fn(usize, f32, f32, f32),
    {
        let track_w = (w - (36.0 * s).round()).min(540.0 * s);
        let track_x = (w - track_w) * 0.5;
        let track_h = (60.0 * s).round();
        draw_pixel_box(
            track_x,
            y,
            track_w,
            track_h,
            pal.track_bg,
            pal.rule,
            pal.track_hi,
            pal.shade,
            1.0,
            false,
        );

        if count == 0 {
            return;
        }

        let cx = w * 0.5;
        let step = (track_w / 5.2).clamp(84.0 * s, 114.0 * s);
        let slot_sz = (46.0 * s).round();
        let focus_w = (68.0 * s).round();
        let focus_h = (84.0 * s).round();

        // Draw non-focused neighbors first, then focused raised Banana Yellow cartridge sleeve on top!
        for pass in 0..2 {
            for rel in -2i32..=2i32 {
                let raw = focused as i32 + rel;
                let idx = raw.rem_euclid(count as i32) as usize;
                // Avoid duplicating slots when fewer than 5 items exist.
                if count < 5 && (raw < 0 || raw >= count as i32) {
                    continue;
                }
                let is_center = rel == 0;
                if (pass == 0 && is_center) || (pass == 1 && !is_center) {
                    continue;
                }
                let smooth_rel = rel as f32 + (focused as f32 - scroll);
                let sx = cx + smooth_rel * step;
                if is_center {
                    let fx = sx - focus_w * 0.5;
                    let fy = y - (8.0 * s).round();
                    // Iconic raised Banana Yellow sleeve with top highlight, rich base, darker bottom lip & START label!
                    draw_rect(
                        fx + (3.0 * s).round(),
                        fy + (4.0 * s).round(),
                        focus_w,
                        focus_h,
                        pal.shade,
                    );
                    draw_rect(fx, fy, focus_w, focus_h, pal.accent.base);
                    draw_rect(
                        fx + 2.0,
                        fy + 2.0,
                        focus_w - 4.0,
                        (7.0 * s).round(),
                        pal.accent.light,
                    );
                    draw_rect(
                        fx + 2.0,
                        fy + focus_h - (16.0 * s).round(),
                        focus_w - 4.0,
                        (14.0 * s).round(),
                        pal.accent.low,
                    );
                    draw_rect_outline(fx, fy, focus_w, focus_h, (2.0 * s).max(1.0), pal.edge);

                    // Inner icon frame
                    let inner = (48.0 * s).round();
                    let ix = sx - inner * 0.5;
                    let iy = fy + (8.0 * s).round();
                    draw_pixel_box(
                        ix,
                        iy,
                        inner,
                        inner,
                        pal.panel_body,
                        pal.edge,
                        pal.panel_band,
                        pal.shade,
                        (1.5 * s).max(1.0),
                        false,
                    );
                    let pad_i = (5.0 * s).round();
                    draw_item(idx, ix + pad_i, iy + pad_i, inner - pad_i * 2.0);

                    // START / 开始 label
                    self.draw_text_centered(
                        start_label,
                        sx,
                        fy + focus_h - (22.0 * s).round(),
                        (12.0 * s).round(),
                        ink_on(pal.accent.base),
                    );
                } else {
                    let ix = sx - slot_sz * 0.5;
                    let iy = y + (track_h - slot_sz) * 0.5;
                    draw_pixel_box(
                        ix,
                        iy,
                        slot_sz,
                        slot_sz,
                        pal.panel_body,
                        pal.edge,
                        pal.panel_band,
                        pal.shade,
                        (1.5 * s).max(1.0),
                        false,
                    );
                    let pad_i = (5.0 * s).round();
                    draw_item(idx, ix + pad_i, iy + pad_i, slot_sz - pad_i * 2.0);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_progress_rail(
        &self,
        pal: &Palette,
        x: f32,
        y: f32,
        w: f32,
        idx: usize,
        total: usize,
        s: f32,
    ) {
        let counter = if total == 0 {
            "00 / 00".to_string()
        } else {
            format!("{:02} / {:02}", idx + 1, total)
        };
        let cw = self.measure(&counter, (11.5 * s).round());
        let rail_w = (w - cw - (12.0 * s).round()).max(60.0);
        let rail_h = (6.0 * s).round();
        let ry = y + (3.0 * s).round();

        draw_rect(x, ry, rail_w, rail_h, pal.rail_bg);
        draw_rect_outline(x, ry, rail_w, rail_h, 1.0, pal.edge);
        if total > 0 {
            let thumb_w = (rail_w / total as f32).clamp(24.0 * s, rail_w);
            let frac = if total <= 1 {
                0.0
            } else {
                idx as f32 / (total - 1) as f32
            };
            let tx = x + 1.0 + frac * (rail_w - 2.0 - thumb_w).max(0.0);
            draw_rect(tx, ry + 1.0, thumb_w, rail_h - 2.0, pal.accent.base);
            draw_rect(tx, ry + 1.0, thumb_w, (2.0 * s).max(1.0), pal.accent.light);
        }
        self.draw_text(&counter, x + w - cw, y, (11.5 * s).round(), pal.muted);
    }

    fn draw_keycap_footer(
        &self,
        pal: &Palette,
        x: f32,
        y: f32,
        w: f32,
        s: f32,
        items: &[(&str, &str, bool)],
    ) {
        if items.is_empty() {
            return;
        }
        let pill_h = (26.0 * s).round();
        let py = y + (3.0 * s).round();
        let key_sz = (11.0 * s).round();
        let lbl_sz = (12.5 * s).round();

        let widths: Vec<f32> = items
            .iter()
            .map(|(k, l, _)| {
                let kw = (self.measure(k, key_sz) + (10.0 * s).round()).max(20.0 * s);
                let lw = self.measure(l, lbl_sz);
                kw + lw + (20.0 * s).round()
            })
            .collect();
        let total_w: f32 = widths.iter().sum();
        let gap = if items.len() > 1 {
            ((w - total_w) / (items.len() - 1) as f32).clamp(6.0 * s, 28.0 * s)
        } else {
            0.0
        };
        let used = total_w + gap * (items.len().saturating_sub(1)) as f32;
        let mut cx = x + ((w - used) * 0.5).max(0.0);

        for ((k, l, highlighted), pw) in items.iter().zip(widths) {
            let (bg, border, band, txt_col) = if *highlighted {
                (pal.fav_body, pal.fav_border, pal.fav_band, pal.fav_ink)
            } else {
                (pal.chip_body, pal.edge, pal.chip_band, pal.ink)
            };
            draw_pixel_box(
                cx,
                py,
                pw,
                pill_h,
                bg,
                border,
                band,
                pal.shade,
                (1.5 * s).max(1.0),
                false,
            );
            let kw = (self.measure(k, key_sz) + (10.0 * s).round()).max(20.0 * s);
            let kh = (16.0 * s).round();
            let kx = cx + (5.0 * s).round();
            let ky = py + (pill_h - kh) * 0.5;
            draw_mini_keycap(kx, ky, kw, kh, pal);
            self.draw_text_centered(
                k,
                kx + kw * 0.5,
                ky + (2.0 * s).round(),
                key_sz,
                pal.kbd_ink,
            );
            self.draw_text(
                l,
                kx + kw + (7.0 * s).round(),
                py + (pill_h - lbl_sz) * 0.45,
                lbl_sz,
                txt_col,
            );
            cx += pw + gap;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_badge(
        &self,
        x: f32,
        y: f32,
        h: f32,
        text: &str,
        bg: Rgba,
        border: Rgba,
        fg: Rgba,
        s: f32,
    ) -> f32 {
        let fs = (10.5 * s).round();
        let w = self.measure(text, fs) + (12.0 * s).round();
        draw_pill(x, y, w, h, bg, border);
        self.draw_text_centered(text, x + w * 0.5, y + (h - fs) * 0.45, fs, fg);
        w
    }

    fn draw_toast(&self, pal: &Palette, w: f32, y: f32, s: f32, text: &str, is_error: bool) {
        let fs = (13.0 * s).round();
        let tw = (self.measure(text, fs) + (28.0 * s).round()).min(w - (32.0 * s).round());
        let th = (28.0 * s).round();
        let tx = (w - tw) * 0.5;
        let (bg, border, fg) = if is_error {
            (pal.fav_body, pal.fav_border, pal.fav_ink)
        } else {
            (pal.accent.base, pal.edge, ink_on(pal.accent.base))
        };
        draw_pixel_box(
            tx,
            y,
            tw,
            th,
            bg,
            border,
            bg,
            pal.shade,
            (1.5 * s).max(1.0),
            true,
        );
        self.draw_text_centered(
            &self.fit(text, tw - (14.0 * s).round(), fs),
            w * 0.5,
            y + (th - fs) * 0.46,
            fs,
            fg,
        );
    }

    fn draw_shelf_icon(&self, shelf: &crate::state::Shelf, x: f32, y: f32, sz: f32) {
        let key = if shelf.icon_key == "banana" {
            "chrome:banana-48".to_string()
        } else if shelf.is_platform_icon {
            format!("plat:{}", shelf.icon_key)
        } else {
            format!("icon:{}", shelf.icon_key)
        };
        if let Some(&tex) = self.textures.get(&key) {
            draw_tex(tex, x, y, sz, sz, Rgba::rgb(255, 255, 255));
        } else if let Some(&fb) = self.textures.get("icon:gamepad") {
            draw_tex(fb, x, y, sz, sz, Rgba::rgb(255, 255, 255));
        }
    }

    fn draw_app_thumb(&self, item: &AppInfo, x: f32, y: f32, sz: f32, pal: &Palette, s: f32) {
        if let Some(Some(tex)) = self.app_icons.get(&item.id) {
            draw_rect(x, y, sz, sz, pal.frame_bg);
            draw_tex(
                *tex,
                x + 1.0,
                y + 1.0,
                sz - 2.0,
                sz - 2.0,
                Rgba::rgb(255, 255, 255),
            );
            draw_rect_outline(x, y, sz, sz, (1.5 * s).max(1.0), pal.frame_border);
            return;
        }
        let col = item
            .color
            .as_deref()
            .and_then(Rgba::from_hex_str)
            .unwrap_or_else(|| Rgba::hex(0x4a9fe0));
        let glyph_key = if item.is_service() {
            "icon:gear"
        } else if item.supports_background_audio() {
            "icon:music"
        } else if !item.is_game() {
            "icon:apps"
        } else {
            match item.platform.as_str() {
                "gba" => "plat:gba",
                "nes" => "plat:nes",
                "snes" => "plat:snes",
                "gb" => "plat:gb",
                "gbc" => "plat:gbc",
                "psp" => "plat:psp",
                "psx" => "plat:psx",
                "n64" => "plat:n64",
                "port" | "portmaster" => "icon:ports",
                _ => "icon:gamepad",
            }
        };
        self.draw_cartridge_card(x, y, sz, col, &item.name, Some(glyph_key), pal, s);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_color_card(
        &self,
        x: f32,
        y: f32,
        sz: f32,
        col: Rgba,
        name: &str,
        pal: &Palette,
        s: f32,
    ) {
        self.draw_cartridge_card(x, y, sz, col, name, Some("icon:store"), pal, s);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_cartridge_card(
        &self,
        x: f32,
        y: f32,
        sz: f32,
        col: Rgba,
        name: &str,
        emblem_key: Option<&str>,
        pal: &Palette,
        s: f32,
    ) {
        let hi = col.mix(Rgba::rgb(255, 255, 255), 0.25);
        let lo = col.mix(Rgba::rgb(0, 0, 0), 0.30);
        // Cartridge shell body + top grip grooves
        draw_rect(x, y, sz, sz, col);
        let top_h = (sz * 0.14).max(3.0);
        draw_rect(x + 2.0, y + 2.0, sz - 4.0, top_h, hi);
        if sz >= 56.0 {
            let ridge_y = y + (sz * 0.055).max(3.0);
            let ridge_w = (sz * 0.18).round();
            draw_rect(
                x + (sz * 0.10).round(),
                ridge_y,
                ridge_w,
                (2.0 * s).max(1.0),
                lo,
            );
            draw_rect(
                x + sz - (sz * 0.10).round() - ridge_w,
                ridge_y,
                ridge_w,
                (2.0 * s).max(1.0),
                lo,
            );
        }
        draw_rect(
            x + 2.0,
            y + sz - (sz * 0.14).max(3.0),
            sz - 4.0,
            (sz * 0.12).max(2.0),
            lo,
        );

        // Inner label plate with pixel emblem (for large Hero cards) or crisp emblem+monogram (for small slots)
        let inset = (sz * 0.14).round().max(4.0);
        let label_y = y + (sz * 0.20).round();
        let label_h = (sz * 0.62).round();
        let label_w = sz - inset * 2.0;
        let plate_bg = if pal.is_dark {
            Rgba::hex(0x17161c).mix(col, 0.22)
        } else {
            Rgba::hex(0xfaf7f0).mix(col, 0.14)
        };
        draw_rect(x + inset, label_y, label_w, label_h, plate_bg);
        draw_rect_outline(x + inset, label_y, label_w, label_h, 1.0, lo);

        if sz >= 72.0 {
            if let Some(key) = emblem_key
                && let Some(&tex) = self.textures.get(key)
            {
                let isz = (label_h * 0.56).round();
                draw_tex(
                    tex,
                    x + (sz - isz) * 0.5,
                    label_y + (label_h * 0.10).round(),
                    isz,
                    isz,
                    Rgba::rgb(255, 255, 255),
                );
            }
            let tag = self.fit(
                &name.to_uppercase(),
                label_w - 8.0,
                (10.5 * s).round().max(9.0),
            );
            self.draw_text_centered(
                &tag,
                x + sz * 0.5,
                label_y + label_h - (16.0 * s).round().max(12.0),
                (10.5 * s).round().max(9.0),
                if pal.is_dark {
                    Rgba::hex(0xf1ede2)
                } else {
                    Rgba::hex(0x2a2620)
                },
            );
        } else if let Some(key) = emblem_key
            && let Some(&tex) = self.textures.get(key)
        {
            let isz = (label_h * 0.78).round();
            draw_tex(
                tex,
                x + (sz - isz) * 0.5,
                label_y + (label_h - isz) * 0.5,
                isz,
                isz,
                Rgba::rgb(255, 255, 255),
            );
        } else {
            let initials: String = name
                .split_whitespace()
                .filter_map(|w| w.chars().next())
                .take(2)
                .collect::<String>()
                .to_uppercase();
            let fs = (sz * 0.34).clamp(10.0, 36.0);
            self.draw_text_centered(
                &initials,
                x + sz * 0.5,
                y + (sz - fs) * 0.46,
                fs,
                ink_on(col),
            );
        }

        draw_rect_outline(x, y, sz, sz, (1.5 * s).max(1.0), pal.frame_border);
    }

    fn pick_font(&self, text: &str) -> Option<rl::Font> {
        if text.is_ascii() {
            self.latin.font.or(self.cjk.font)
        } else {
            self.cjk.font.or(self.latin.font)
        }
    }

    fn measure(&self, text: &str, size: f32) -> f32 {
        let clean = text.replace('\0', "");
        let cstr = CString::new(clean).unwrap_or_default();
        unsafe {
            match self.pick_font(text) {
                Some(font) => rl::MeasureTextEx(font, cstr.as_ptr(), size, 1.0).x,
                None => rl::MeasureText(cstr.as_ptr(), size as i32) as f32,
            }
        }
    }

    fn fit(&self, text: &str, max_w: f32, size: f32) -> String {
        if self.measure(text, size) <= max_w {
            return text.to_string();
        }
        let mut out = String::new();
        for ch in text.chars() {
            let mut next = out.clone();
            next.push(ch);
            next.push('…');
            if self.measure(&next, size) > max_w {
                break;
            }
            out.push(ch);
        }
        if !out.is_empty() {
            out.push('…');
        }
        out
    }

    fn draw_text(&self, text: &str, x: f32, y: f32, size: f32, color: Rgba) {
        if !text.is_ascii() {
            let mut pending = self.pending_glyphs.borrow_mut();
            for ch in text.chars() {
                if !ch.is_ascii() && !ch.is_control() && !self.cjk.chars.contains(&ch) {
                    pending.insert(ch);
                }
            }
        }
        let clean = text.replace('\0', "");
        let cstr = CString::new(clean).unwrap_or_default();
        unsafe {
            match self.pick_font(text) {
                Some(font) => rl::DrawTextEx(
                    font,
                    cstr.as_ptr(),
                    rl::Vector2 {
                        x: x.round(),
                        y: y.round(),
                    },
                    size,
                    1.0,
                    color.to_rl(),
                ),
                None => rl::DrawText(
                    cstr.as_ptr(),
                    x.round() as i32,
                    y.round() as i32,
                    size as i32,
                    color.to_rl(),
                ),
            }
        }
    }

    fn draw_text_centered(&self, text: &str, cx: f32, y: f32, size: f32, color: Rgba) {
        let tw = self.measure(text, size);
        self.draw_text(text, cx - tw * 0.5, y, size, color);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_wrapped(
        &self,
        text: &str,
        x: f32,
        y: f32,
        max_w: f32,
        size: f32,
        max_lines: usize,
        color: Rgba,
    ) -> f32 {
        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new();
        for ch in text.chars() {
            if ch == '\n' {
                lines.push(std::mem::take(&mut cur));
                continue;
            }
            let mut cand = cur.clone();
            cand.push(ch);
            if !cur.is_empty() && self.measure(&cand, size) > max_w {
                // Break cleanly at last space for Latin words when available
                if let Some(sp) = cur.rfind(' ')
                    && sp > 0
                {
                    let tail = cur[sp + 1..].to_string();
                    cur.truncate(sp);
                    lines.push(cur);
                    cur = tail;
                    cur.push(ch);
                    continue;
                }
                lines.push(std::mem::take(&mut cur));
            }
            cur.push(ch);
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        let line_h = (size * 1.35).round();
        let shown = lines.len().min(max_lines);
        for (i, line) in lines.into_iter().take(shown).enumerate() {
            self.draw_text(&line, x, y + i as f32 * line_h, size, color);
        }
        shown as f32 * line_h
    }

    pub fn unload(&mut self) {
        self.latin.unload();
        self.cjk.unload();
        if let Some((_, tex)) = self.dot_tile.take() {
            unsafe { rl::UnloadTexture(tex) };
        }
        for (_, tex) in self.textures.drain() {
            unsafe { rl::UnloadTexture(tex) };
        }
        for (_, tex) in self.app_icons.drain() {
            if let Some(t) = tex {
                unsafe { rl::UnloadTexture(t) };
            }
        }
    }
}

fn draw_rect(x: f32, y: f32, w: f32, h: f32, color: Rgba) {
    unsafe {
        rl::DrawRectangle(
            x.round() as i32,
            y.round() as i32,
            w.round().max(1.0) as i32,
            h.round().max(1.0) as i32,
            color.to_rl(),
        );
    }
}

fn draw_rect_outline(x: f32, y: f32, w: f32, h: f32, thick: f32, color: Rgba) {
    unsafe {
        rl::DrawRectangleLinesEx(
            rl::Rectangle {
                x: x.round(),
                y: y.round(),
                width: w.round(),
                height: h.round(),
            },
            thick.max(1.0),
            color.to_rl(),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_pixel_box(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    bg: Rgba,
    border: Rgba,
    top_band: Rgba,
    shadow: Rgba,
    border_w: f32,
    drop_shadow: bool,
) {
    if drop_shadow {
        draw_rect(x + 2.0, y + 3.0, w, h, shadow);
    }
    draw_rect(x, y, w, h, bg);
    if h > 10.0 {
        draw_rect(
            x + border_w,
            y + border_w,
            w - border_w * 2.0,
            2.0,
            top_band,
        );
    }
    draw_rect_outline(x, y, w, h, border_w, border);
}

fn draw_hero_sheet(x: f32, y: f32, w: f32, h: f32, fill: Rgba, pal: &Palette, s: f32) {
    let bw = (1.5 * s).max(1.0);
    draw_rect(x + 2.0, y + 3.0, w, h, pal.shade);
    draw_rect(x, y, w, h, fill);
    draw_rect(
        x + bw,
        y + bw,
        w - bw * 2.0,
        (3.0 * s).max(2.0),
        pal.sheet_hi,
    );
    draw_rect(
        x + bw,
        y + h - (4.0 * s).max(2.0),
        w - bw * 2.0,
        (3.0 * s).max(2.0),
        pal.sheet_lo,
    );
    draw_rect_outline(x, y, w, h, bw, pal.edge);
}

fn draw_icon_badge(x: f32, y: f32, sz: f32, pal: &Palette, s: f32) {
    draw_pixel_box(
        x,
        y,
        sz,
        sz,
        pal.panel_body,
        pal.edge,
        pal.panel_band,
        pal.shade,
        (1.5 * s).max(1.0),
        true,
    );
}

fn draw_mini_keycap(x: f32, y: f32, w: f32, h: f32, pal: &Palette) {
    draw_rect(x, y, w, h, pal.kbd_bg);
}

fn draw_pill(x: f32, y: f32, w: f32, h: f32, bg: Rgba, border: Rgba) {
    draw_rect(x, y, w, h, bg);
    draw_rect_outline(x, y, w, h, 1.0, border);
}

fn draw_meter(x: f32, y: f32, w: f32, h: f32, frac: f32, pal: &Palette) {
    draw_rect(x, y, w, h, pal.meter_bg);
    let fill = ((w - 4.0) * frac.clamp(0.0, 1.0)).max(0.0);
    if fill > 0.0 {
        draw_rect(x + 2.0, y + 2.0, fill, h - 4.0, pal.accent.base);
        draw_rect(x + 2.0, y + 2.0, fill, 2.0, pal.accent.light);
    }
    draw_rect_outline(x, y, w, h, 1.5, pal.edge);
}

fn draw_tex(tex: rl::Texture2D, x: f32, y: f32, w: f32, h: f32, tint: Rgba) {
    let src = rl::Rectangle {
        x: 0.0,
        y: 0.0,
        width: tex.width as f32,
        height: tex.height as f32,
    };
    let dst = rl::Rectangle {
        x: x.round(),
        y: y.round(),
        width: w.round(),
        height: h.round(),
    };
    unsafe {
        rl::DrawTexturePro(
            tex,
            src,
            dst,
            rl::Vector2 { x: 0.0, y: 0.0 },
            0.0,
            tint.to_rl(),
        );
    }
}

fn draw_qr_card(x: f32, y: f32, box_sz: f32, qr: &QrMatrix, pal: &Palette) {
    draw_rect(x + 2.0, y + 3.0, box_sz, box_sz, pal.shade);
    draw_rect(x, y, box_sz, box_sz, Rgba::hex(0xf8f6f0));
    draw_rect_outline(x, y, box_sz, box_sz, 2.0, pal.edge);
    let quiet = 2usize;
    let total_mods = qr.width + quiet * 2;
    let cell = (box_sz / total_mods as f32).floor().max(1.0);
    let used = cell * total_mods as f32;
    let ox = x + ((box_sz - used) * 0.5).floor();
    let oy = y + ((box_sz - used) * 0.5).floor();
    let dark = Rgba::hex(0x17161c);
    for my in 0..qr.width {
        for mx in 0..qr.width {
            if qr.is_dark(mx, my) {
                draw_rect(
                    ox + (mx + quiet) as f32 * cell,
                    oy + (my + quiet) as f32 * cell,
                    cell,
                    cell,
                    dark,
                );
            }
        }
    }
}

fn format_local_clock(clock_24h: bool) -> String {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return "12:00".into();
        }
        let mon = tm.tm_mon + 1;
        let day = tm.tm_mday;
        let hr = tm.tm_hour;
        let min = tm.tm_min;
        if clock_24h {
            format!("{mon:02}/{day:02} {hr:02}:{min:02}")
        } else {
            let (h12, ampm) = match hr {
                0 => (12, "AM"),
                1..=11 => (hr, "AM"),
                12 => (12, "PM"),
                _ => (hr - 12, "PM"),
            };
            format!("{mon:02}/{day:02} {h12:02}:{min:02} {ampm}")
        }
    }
}
