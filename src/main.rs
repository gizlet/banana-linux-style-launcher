//! Entry point for Banana Style Launcher — an official full-featured custom
//! home-screen launcher example for Gizlet OS.
//!
//! Normal handheld / mock usage:
//!   GIZLET_HOST_SOCK=/path/to/sock banana-style-launcher
//!
//! Inspection without opening a window:
//!   GIZLET_HOST_SOCK=/path/to/sock banana-style-launcher --list
//!
//! Standalone local preview (without `gizlet host mock`):
//!   banana-style-launcher --demo [--lang zh-CN] [--width 1024 --height 768]
//!
//! Automated 1024x768 Store screenshot capture:
//!   banana-style-launcher --capture store/screenshots

use banana_style_launcher::app::{LauncherApp, Modal, Screen};
use banana_style_launcher::audio::{OtherAudio, SoundBank};
use banana_style_launcher::host::HostClient;
use banana_style_launcher::i18n::Lang;
use banana_style_launcher::render::{Renderer, find_assets_dir};
use banana_style_launcher::state::ShelfKind;
use banana_style_launcher::store;
use banana_style_launcher::theme::{AccentId, ThemeMode};
use gizlet_device_input::{Button, Input};
use raylib_sys as rl;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

const ALL_BUTTONS: [Button; 14] = [
    Button::Up,
    Button::Down,
    Button::Left,
    Button::Right,
    Button::A,
    Button::B,
    Button::X,
    Button::Y,
    Button::L1,
    Button::R1,
    Button::L2,
    Button::R2,
    Button::Start,
    Button::Select,
];

struct CliArgs {
    list_only: bool,
    demo: bool,
    lang: String,
    width: i32,
    height: i32,
    custom_size: bool,
    capture_dir: Option<PathBuf>,
    capture_store_dir: Option<PathBuf>,
    no_welcome: bool,
}

fn parse_args() -> CliArgs {
    let mut out = CliArgs {
        list_only: false,
        demo: false,
        lang: "en".into(),
        width: 640,
        height: 480,
        custom_size: false,
        capture_dir: None,
        capture_store_dir: None,
        no_welcome: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--list" => out.list_only = true,
            "--demo" => out.demo = true,
            "--no-welcome" => out.no_welcome = true,
            "--lang" => {
                if let Some(v) = it.next() {
                    out.lang = v;
                }
            }
            "--width" => {
                if let Some(v) = it.next().and_then(|s| s.parse().ok()) {
                    out.width = v;
                    out.custom_size = true;
                }
            }
            "--height" => {
                if let Some(v) = it.next().and_then(|s| s.parse().ok()) {
                    out.height = v;
                    out.custom_size = true;
                }
            }
            "--capture" => {
                if let Some(v) = it.next() {
                    out.capture_dir = Some(PathBuf::from(v));
                    out.demo = true;
                    if !out.custom_size {
                        out.width = 1024;
                        out.height = 768;
                    }
                }
            }
            "--capture-store" => {
                if let Some(v) = it.next() {
                    out.capture_store_dir = Some(PathBuf::from(v));
                    out.demo = true;
                    out.width = 1024;
                    out.height = 768;
                }
            }
            _ => {}
        }
    }
    out
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = parse_args();

    let host = if args.demo && std::env::var_os(banana_style_launcher::host::ENV_SOCK).is_none() {
        HostClient::standalone(&args.lang)
    } else {
        match HostClient::from_env() {
            Some(Ok(h)) => h,
            Some(Err(e)) => return Err(format!("failed to connect GIZLET_HOST_SOCK: {e}").into()),
            None if args.demo => HostClient::standalone(&args.lang),
            None => {
                return Err(
                    "GIZLET_HOST_SOCK is not set. Set Banana Style Launcher as your home launcher \
                     on Gizlet OS, run beside `gizlet host mock --socket /tmp/gizlet-host.sock`, \
                     or pass `--demo` for a standalone preview."
                        .into(),
                );
            }
        }
    };

    if args.list_only {
        return print_summary(host);
    }

    let is_capture = args.capture_dir.is_some() || args.capture_store_dir.is_some();
    let persist = !is_capture && !host.is_standalone();
    let mut app = LauncherApp::new(host, persist, args.no_welcome || is_capture);
    let assets_dir = find_assets_dir();

    // Background public Gizlet Store catalog fetch (no host permission required).
    let (picks_tx, picks_rx) = mpsc::channel();
    if !is_capture && !app.host.kids_mode() && !app.host.is_standalone() {
        std::thread::spawn(move || {
            let mut wait = Duration::from_secs(2);
            loop {
                if let Ok(found) = store::fetch_picks(12) {
                    let _ = picks_tx.send(found);
                    return;
                }
                std::thread::sleep(wait);
                wait = (wait * 2).min(Duration::from_secs(60));
            }
        });
    }

    let other_audio = if is_capture {
        OtherAudio::default()
    } else {
        OtherAudio::start()
    };

    const KMS: bool = cfg!(all(target_os = "linux", feature = "gizlet-os"));
    let hidden = is_capture || std::env::var_os("GIZLET_HIDDEN").is_some_and(|v| v == "1");
    let mut flags = rl::ConfigFlags::FLAG_VSYNC_HINT as u32;
    if !KMS {
        if hidden {
            flags |= rl::ConfigFlags::FLAG_WINDOW_HIDDEN as u32;
            #[cfg(all(target_os = "macos", not(feature = "gizlet-os")))]
            unsafe {
                unsafe extern "C" {
                    fn glfwInitHint(hint: std::ffi::c_int, value: std::ffi::c_int);
                }
                // GLFW_COCOA_MENUBAR off so headless capture stays non-intrusive.
                glfwInitHint(0x0005_1002, 0);
            }
        } else {
            flags |= rl::ConfigFlags::FLAG_WINDOW_RESIZABLE as u32;
        }
    }

    let (init_w, init_h) = if KMS {
        (0, 0)
    } else {
        (args.width, args.height)
    };
    unsafe {
        rl::SetTraceLogLevel(if KMS {
            rl::TraceLogLevel::LOG_INFO as i32
        } else {
            rl::TraceLogLevel::LOG_ERROR as i32
        });
        rl::SetConfigFlags(flags);
        rl::InitWindow(init_w, init_h, c"Banana Style Launcher".as_ptr());
        if !rl::IsWindowReady() {
            return Err("could not open display window".into());
        }
        if KMS {
            rl::SetTraceLogLevel(rl::TraceLogLevel::LOG_ERROR as i32);
        }
        rl::SetExitKey(0);
        rl::SetTargetFPS(60);
    }

    let mut sounds = SoundBank::load(&assets_dir.join("sounds"), !is_capture);
    let mut renderer = Renderer::new(assets_dir.clone());

    if let Some(store_dir) = args.capture_store_dir {
        let shots_dir = store_dir.join("screenshots");
        let res =
            capture_store_screenshots(&mut app, &mut renderer, &shots_dir, args.width, args.height)
                .and_then(|()| render_store_art(&assets_dir, &store_dir));
        renderer.unload();
        sounds.unload();
        unsafe { rl::CloseWindow() };
        return res;
    }

    if let Some(dir) = args.capture_dir {
        let res = capture_store_screenshots(&mut app, &mut renderer, &dir, args.width, args.height);
        renderer.unload();
        sounds.unload();
        unsafe { rl::CloseWindow() };
        return res;
    }

    let mut input = Input::default();
    while !app.should_exit && !unsafe { rl::WindowShouldClose() } {
        let dt = unsafe { rl::GetFrameTime() }.clamp(0.001, 0.1);
        app.other_audio = other_audio.playing();
        app.tick(dt);

        if let Ok(found) = picks_rx.try_recv() {
            app.set_store_picks(found);
        }

        let frame = input.read(unsafe { rl::GetTime() });
        for btn in ALL_BUTTONS {
            if frame.presses[btn as usize] {
                app.on_button(btn);
            }
        }

        let sfx_on = app.sounds_enabled();
        let other = app.other_audio;
        for cue in app.pending_cues.drain(..) {
            sounds.play(cue, sfx_on, other);
        }

        let (sw, sh) = unsafe { (rl::GetScreenWidth().max(1), rl::GetScreenHeight().max(1)) };
        renderer.draw_frame(&app, sw, sh);
    }

    app.save_if_enabled();
    renderer.unload();
    sounds.unload();
    unsafe { rl::CloseWindow() };
    if app.exit_code != 0 {
        std::process::exit(app.exit_code);
    }
    Ok(())
}

fn print_summary(host: HostClient) -> Result<(), Box<dyn std::error::Error>> {
    let app = LauncherApp::new(host, false, true);
    let h = app.host.hello();
    println!(
        "mode={} kids={} profile={} lang={} capabilities={:?}",
        h.mode.as_str(),
        h.kids_mode,
        h.profile.name,
        h.profile.language,
        h.capabilities
    );
    if let Some(err) = &app.apps_error {
        println!("apps_error={err}");
    }
    println!("shelves ({}):", app.shelves.len());
    for s in &app.shelves {
        println!(
            "  - [{}] {} ({} items)",
            s.key,
            s.title(Lang::En),
            s.app_indices.len()
        );
    }
    println!("apps ({}):", app.apps.len());
    for a in &app.apps {
        println!(
            "  - {} ({}, {}, platform={})",
            a.name, a.id, a.kind, a.platform
        );
    }
    println!(
        "status: battery={:?}% charging={} net={:?} vol={}% muted={} bright={}%",
        app.status.battery_percent,
        app.status.battery_charging,
        app.status.network_kind,
        app.status.volume,
        app.status.muted,
        app.status.brightness
    );
    Ok(())
}

fn capture_store_screenshots(
    app: &mut LauncherApp,
    renderer: &mut Renderer,
    dir: &Path,
    w: i32,
    h: i32,
) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(dir)?;
    app.saved.favorites.insert("io.gizlet.overeaten".into());
    app.saved.favorites.insert("io.gizlet.rustcraft".into());
    app.saved.favorites.insert("io.gizlet.little-prince".into());
    app.shelves =
        banana_style_launcher::state::build_shelves(&app.apps, &app.saved.favorites, false);

    let snap = |app: &LauncherApp,
                renderer: &mut Renderer,
                name: &str|
     -> Result<(), Box<dyn std::error::Error>> {
        // Render 2 frames so textures & glyphs settle completely before screenshot.
        renderer.draw_frame(app, w, h);
        renderer.draw_frame(app, w, h);
        let out = dir.join(name);
        let c = CString::new(out.to_string_lossy().as_bytes())?;
        unsafe { rl::TakeScreenshot(c.as_ptr()) };
        if !out.is_file() {
            return Err(format!("failed to write screenshot {}", out.display()).into());
        }
        Ok(())
    };

    // 1. Home Dark (Games shelf focused — iconic BananaOS yellow slot)
    let games_idx = app
        .shelves
        .iter()
        .position(|s| s.kind == ShelfKind::Games)
        .unwrap_or(0);
    app.saved.theme = ThemeMode::Dark;
    app.saved.accent = AccentId::Yellow;
    app.screen = Screen::Home;
    app.modal = Modal::None;
    app.shelf_idx = games_idx;
    app.shelf_scroll_from = games_idx as f32;
    app.shelf_scroll_t = 1.0;
    snap(app, renderer, "01-home-dark.png")?;

    // 2. Library view (Games shelf, Overeaten focused)
    app.screen = Screen::Library;
    app.lib_idx = 0;
    app.lib_scroll_from = 0.0;
    app.lib_scroll_t = 1.0;
    snap(app, renderer, "02-library.png")?;

    // 3. Home Light theme (authentic BananaOS warm cream palette)
    app.saved.theme = ThemeMode::Light;
    app.screen = Screen::Home;
    snap(app, renderer, "03-home-light.png")?;

    // 4. BananaOS 6-card Device Tools / Settings Hub (Dark theme)
    app.saved.theme = ThemeMode::Dark;
    app.screen = Screen::Tools;
    app.tools_cursor = 0;
    snap(app, renderer, "04-tools-hub.png")?;

    // 5. START Quick Menu overlay on Home
    app.screen = Screen::Home;
    app.modal = Modal::QuickMenu { cursor: 2 };
    snap(app, renderer, "05-quick-menu.png")?;

    // 6. About BananaOS & Website QR attribution screen
    app.modal = Modal::None;
    app.screen = Screen::AboutBanana;
    app.about_tab = 0;
    app.about_qr_github = false;
    snap(app, renderer, "06-about-bananaos.png")?;

    Ok(())
}

fn export_render_texture(
    rt: rl::RenderTexture2D,
    out: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        let mut img = rl::LoadImageFromTexture(rt.texture);
        rl::ImageFlipVertical(&mut img);
        let c = CString::new(out.to_string_lossy().as_bytes())?;
        let ok = rl::ExportImage(img, c.as_ptr());
        rl::UnloadImage(img);
        if !ok {
            return Err(format!("failed to export {}", out.display()).into());
        }
    }
    Ok(())
}

fn make_dot_tile_tex(bg: [u8; 3], dot_a: [u8; 3], dot_b: [u8; 3]) -> rl::Texture2D {
    let mut px = [0u8; 4 * 4 * 4];
    for y in 0..4usize {
        for x in 0..4usize {
            let c = if x == 0 && y == 0 {
                dot_a
            } else if x == 2 && y == 2 {
                dot_b
            } else {
                bg
            };
            let i = (y * 4 + x) * 4;
            px[i] = c[0];
            px[i + 1] = c[1];
            px[i + 2] = c[2];
            px[i + 3] = 255;
        }
    }
    let img = rl::Image {
        data: px.as_mut_ptr().cast(),
        width: 4,
        height: 4,
        mipmaps: 1,
        format: rl::PixelFormat::PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 as i32,
    };
    unsafe {
        let tex = rl::LoadTextureFromImage(img);
        rl::SetTextureFilter(tex, rl::TextureFilter::TEXTURE_FILTER_POINT as i32);
        rl::SetTextureWrap(tex, rl::TextureWrap::TEXTURE_WRAP_REPEAT as i32);
        tex
    }
}

fn render_store_art(assets_dir: &Path, store_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let load_tex = |p: &Path, point: bool| -> Option<rl::Texture2D> {
        let c = CString::new(p.to_string_lossy().as_bytes()).ok()?;
        let t = unsafe { rl::LoadTexture(c.as_ptr()) };
        if t.id == 0 {
            return None;
        }
        unsafe {
            rl::SetTextureFilter(
                t,
                if point {
                    rl::TextureFilter::TEXTURE_FILTER_POINT as i32
                } else {
                    rl::TextureFilter::TEXTURE_FILTER_BILINEAR as i32
                },
            );
        }
        Some(t)
    };

    let font_path = assets_dir.join("fonts/PixelifySans-Medium.ttf");
    let font_c = CString::new(font_path.to_string_lossy().as_bytes())?;
    let font = unsafe {
        let f = rl::LoadFontEx(font_c.as_ptr(), 128, std::ptr::null_mut(), 95);
        rl::SetTextureFilter(f.texture, rl::TextureFilter::TEXTURE_FILTER_BILINEAR as i32);
        f
    };
    let banana = load_tex(&assets_dir.join("chrome/banana-48.png"), true);
    let shot_dark = load_tex(&store_dir.join("screenshots/01-home-dark.png"), false);
    let shot_light = load_tex(&store_dir.join("screenshots/03-home-light.png"), false);
    let dot_tile = make_dot_tile_tex([0x17, 0x16, 0x1c], [0x2f, 0x2d, 0x36], [0x22, 0x20, 0x28]);

    let c_hex = |v: u32| rl::Color {
        r: ((v >> 16) & 0xff) as u8,
        g: ((v >> 8) & 0xff) as u8,
        b: (v & 0xff) as u8,
        a: 255,
    };
    let c_rgba = |r: u8, g: u8, b: u8, a: u8| rl::Color { r, g, b, a };
    let draw_txt = |s: &str, x: f32, y: f32, sz: f32, col: rl::Color| {
        let cs = CString::new(s).unwrap_or_default();
        unsafe { rl::DrawTextEx(font, cs.as_ptr(), rl::Vector2 { x, y }, sz, 2.0, col) };
    };
    let meas = |s: &str, sz: f32| -> f32 {
        let cs = CString::new(s).unwrap_or_default();
        unsafe { rl::MeasureTextEx(font, cs.as_ptr(), sz, 2.0).x }
    };

    // --- 1. Store Icon (512x512 full-bleed opaque square) ---
    let icon_rt = unsafe { rl::LoadRenderTexture(512, 512) };
    unsafe {
        rl::BeginTextureMode(icon_rt);
        rl::ClearBackground(c_hex(0x17161c));
        rl::DrawTexturePro(
            dot_tile,
            rl::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 128.0,
                height: 128.0,
            },
            rl::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 512.0,
                height: 512.0,
            },
            rl::Vector2 { x: 0.0, y: 0.0 },
            0.0,
            c_hex(0xffffff),
        );
        // Deep Banana teal inset panel
        rl::DrawRectangle(28, 28, 456, 456, c_hex(0x243e41));
        rl::DrawRectangle(34, 34, 444, 14, c_rgba(255, 255, 255, 36));
        rl::DrawRectangle(34, 464, 444, 14, c_rgba(0, 0, 0, 95));
        rl::DrawRectangleLinesEx(
            rl::Rectangle {
                x: 28.0,
                y: 28.0,
                width: 456.0,
                height: 456.0,
            },
            6.0,
            c_hex(0xe8e2d3),
        );

        // Iconic raised Banana Yellow focus cartridge sleeve
        let (sx, sy, sw, sh) = (96, 66, 320, 380);
        rl::DrawRectangle(sx + 12, sy + 14, sw, sh, c_rgba(0, 0, 0, 120));
        rl::DrawRectangle(sx, sy, sw, sh, c_hex(0xf0b429));
        rl::DrawRectangle(sx + 6, sy + 6, sw - 12, 26, c_hex(0xffe68a));
        rl::DrawRectangle(sx + 6, sy + sh - 58, sw - 12, 52, c_hex(0xc98f12));
        rl::DrawRectangleLinesEx(
            rl::Rectangle {
                x: sx as f32,
                y: sy as f32,
                width: sw as f32,
                height: sh as f32,
            },
            8.0,
            c_hex(0xe8e2d3),
        );

        // Inner dark icon socket
        let (ix, iy, isz) = (138, 104, 236);
        rl::DrawRectangle(ix, iy, isz, isz, c_hex(0x17161c));
        rl::DrawRectangle(ix + 6, iy + 6, isz - 12, 10, c_hex(0x3a3540));
        rl::DrawRectangleLinesEx(
            rl::Rectangle {
                x: ix as f32,
                y: iy as f32,
                width: isz as f32,
                height: isz as f32,
            },
            6.0,
            c_hex(0xe8e2d3),
        );
        if let Some(b) = banana {
            rl::DrawTexturePro(
                b,
                rl::Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: b.width as f32,
                    height: b.height as f32,
                },
                rl::Rectangle {
                    x: 160.0,
                    y: 126.0,
                    width: 192.0,
                    height: 192.0,
                },
                rl::Vector2 { x: 0.0, y: 0.0 },
                0.0,
                c_hex(0xffffff),
            );
        }
        let stw = meas("START", 48.0);
        draw_txt("START", 256.0 - stw * 0.5, 366.0, 48.0, c_hex(0x17161c));
        rl::EndTextureMode();
    }
    export_render_texture(icon_rt, &store_dir.join("icon.png"))?;
    unsafe { rl::UnloadRenderTexture(icon_rt) };

    // --- 2. Store Cover (1920x1080 16:9 key art) ---
    let cover_rt = unsafe { rl::LoadRenderTexture(1920, 1080) };
    unsafe {
        rl::BeginTextureMode(cover_rt);
        rl::ClearBackground(c_hex(0x17161c));
        rl::DrawTexturePro(
            dot_tile,
            rl::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 480.0,
                height: 270.0,
            },
            rl::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
            rl::Vector2 { x: 0.0, y: 0.0 },
            0.0,
            c_hex(0xffffff),
        );
        // Subtle architectural accent bands
        rl::DrawRectangle(0, 0, 1920, 10, c_hex(0xf0b429));
        rl::DrawRectangle(0, 1070, 1920, 10, c_hex(0x234346));

        // Deep Banana teal right-hand showcase mat
        rl::DrawRectangle(880, 74, 968, 932, c_hex(0x1e3338));
        rl::DrawRectangle(884, 78, 960, 10, c_rgba(255, 255, 255, 24));
        rl::DrawRectangle(884, 992, 960, 10, c_rgba(0, 0, 0, 80));
        rl::DrawRectangleLinesEx(
            rl::Rectangle {
                x: 880.0,
                y: 74.0,
                width: 968.0,
                height: 932.0,
            },
            4.0,
            c_hex(0x6e6878),
        );

        // Left hero typography & Banana brand mark
        let lx = 104.0f32;
        if let Some(b) = banana {
            rl::DrawTexturePro(
                b,
                rl::Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: b.width as f32,
                    height: b.height as f32,
                },
                rl::Rectangle {
                    x: lx,
                    y: 128.0,
                    width: 192.0,
                    height: 192.0,
                },
                rl::Vector2 { x: 0.0, y: 0.0 },
                0.0,
                c_hex(0xffffff),
            );
        }
        draw_txt("BANANA", lx, 344.0, 128.0, c_hex(0xf0b429));
        draw_txt("STYLE", lx, 466.0, 128.0, c_hex(0xf1ede2));
        draw_txt(
            "PIXEL LAUNCHER FOR GIZLET OS",
            lx + 4.0,
            622.0,
            38.0,
            c_hex(0xe8e2d3),
        );

        // Signature two-tone progress bar
        rl::DrawRectangle(lx as i32, 696, 680, 14, c_hex(0x2e2b33));
        rl::DrawRectangle(lx as i32, 696, 240, 14, c_hex(0xf0b429));
        rl::DrawRectangle(lx as i32, 696, 240, 4, c_hex(0xffe68a));

        // 3 crisp feature badges
        let badges: [(&str, u32, u32, u32); 3] = [
            ("DARK & LIGHT", 0xf0b429, 0x17161c, 0xffe68a),
            ("7 ACCENTS", 0x262219, 0xf1ede2, 0x45403d),
            ("60 FPS", 0x262219, 0xf1ede2, 0x45403d),
        ];
        let mut bx = lx;
        for (label, bg, fg, hi) in badges {
            let bw = meas(label, 34.0) + 46.0;
            let bh = 66.0f32;
            let by = 754.0f32;
            rl::DrawRectangle(
                bx as i32 + 5,
                by as i32 + 6,
                bw as i32,
                bh as i32,
                c_rgba(0, 0, 0, 120),
            );
            rl::DrawRectangle(bx as i32, by as i32, bw as i32, bh as i32, c_hex(bg));
            rl::DrawRectangle(bx as i32 + 3, by as i32 + 3, bw as i32 - 6, 8, c_hex(hi));
            rl::DrawRectangleLinesEx(
                rl::Rectangle {
                    x: bx,
                    y: by,
                    width: bw,
                    height: bh,
                },
                3.0,
                c_hex(0xe8e2d3),
            );
            draw_txt(label, bx + 23.0, by + 16.0, 34.0, c_hex(fg));
            bx += bw + 20.0;
        }
        draw_txt(
            "Inspired by BananaOS  -  bananaos-cfw.dev",
            lx + 4.0,
            888.0,
            30.0,
            c_hex(0xa39d8e),
        );

        // Right layered handheld screens (Light peeking behind + Dark prominent in front)
        if let Some(lt) = shot_light {
            let (fx, fy, fw, fh) = (1244, 118, 560, 420);
            rl::DrawRectangle(
                fx - 14 + 10,
                fy - 14 + 12,
                fw + 28,
                fh + 28,
                c_rgba(0, 0, 0, 140),
            );
            rl::DrawRectangle(fx - 14, fy - 14, fw + 28, fh + 28, c_hex(0x2c2934));
            rl::DrawRectangleLinesEx(
                rl::Rectangle {
                    x: (fx - 14) as f32,
                    y: (fy - 14) as f32,
                    width: (fw + 28) as f32,
                    height: (fh + 28) as f32,
                },
                4.0,
                c_hex(0x6e6878),
            );
            rl::DrawTexturePro(
                lt,
                rl::Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: lt.width as f32,
                    height: lt.height as f32,
                },
                rl::Rectangle {
                    x: fx as f32,
                    y: fy as f32,
                    width: fw as f32,
                    height: fh as f32,
                },
                rl::Vector2 { x: 0.0, y: 0.0 },
                0.0,
                c_hex(0xffffff),
            );
        }
        if let Some(dk) = shot_dark {
            let (fx, fy, fw, fh) = (952, 342, 760, 570);
            // Outer pixel handheld chassis bezel
            rl::DrawRectangle(
                fx - 26 + 14,
                fy - 26 + 16,
                fw + 52,
                fh + 66,
                c_rgba(0, 0, 0, 175),
            );
            rl::DrawRectangle(fx - 26, fy - 26, fw + 52, fh + 66, c_hex(0x282630));
            rl::DrawRectangle(fx - 22, fy - 22, fw + 44, 10, c_hex(0x3f3c4a));
            rl::DrawRectangleLinesEx(
                rl::Rectangle {
                    x: (fx - 26) as f32,
                    y: (fy - 26) as f32,
                    width: (fw + 52) as f32,
                    height: (fh + 66) as f32,
                },
                5.0,
                c_hex(0xe8e2d3),
            );
            // Inner black screen frame
            rl::DrawRectangle(fx - 8, fy - 8, fw + 16, fh + 16, c_hex(0x0b0a0d));
            rl::DrawTexturePro(
                dk,
                rl::Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: dk.width as f32,
                    height: dk.height as f32,
                },
                rl::Rectangle {
                    x: fx as f32,
                    y: fy as f32,
                    width: fw as f32,
                    height: fh as f32,
                },
                rl::Vector2 { x: 0.0, y: 0.0 },
                0.0,
                c_hex(0xffffff),
            );
            // Green handheld power LED centered below screen
            rl::DrawRectangle(fx + fw / 2 - 7, fy + fh + 16, 14, 14, c_hex(0x56bf6b));
        }

        rl::EndTextureMode();
    }
    export_render_texture(cover_rt, &store_dir.join("cover.png"))?;
    unsafe {
        rl::UnloadRenderTexture(cover_rt);
        rl::UnloadFont(font);
        rl::UnloadTexture(dot_tile);
        if let Some(t) = banana {
            rl::UnloadTexture(t);
        }
        if let Some(t) = shot_dark {
            rl::UnloadTexture(t);
        }
        if let Some(t) = shot_light {
            rl::UnloadTexture(t);
        }
    }
    Ok(())
}
