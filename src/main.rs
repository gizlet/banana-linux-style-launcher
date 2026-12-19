//! Entry point for Banana Style Launcher — a full-featured BananaOS-inspired
//! launcher for Gizlet OS supporting both direct secondary launch (pressing A
//! from Home/Store) and full Home Launcher replacement (`GIZLET_HOST_SOCK`).
//!
//! Home Launcher / mock usage:
//!   GIZLET_HOST_SOCK=/path/to/sock banana-style-launcher
//!
//! Direct secondary launch on Gizlet OS (via `GIZLET_BROKER`):
//!   Uses a lightweight parent supervisor that frees KMS/DRM/EGL/audio while
//!   launching apps via `gizlet run <ID>`, then brings Banana Style Launcher back.
//!
//! Inspection without opening a window:
//!   banana-style-launcher --list
//!
//! Standalone local preview (without `gizlet host mock`):
//!   banana-style-launcher --demo [--lang zh-CN] [--width 1024 --height 768]
//!
//! Automated Store screenshot & card art capture:
//!   banana-style-launcher --capture-store store
//!
//! Multi-resolution layout verification:
//!   banana-style-launcher --capture-sizes /path/to/out [--lang zh-CN]

use banana_style_launcher::app::{LauncherApp, Modal, Screen};
use banana_style_launcher::audio::{OtherAudio, SoundBank};
use banana_style_launcher::host::{
    HostClient, broker_env_present, clear_secondary_launch_request, fetch_store_updates,
    gizlet_cli, read_secondary_launch_request, write_secondary_launch_request,
};
use banana_style_launcher::i18n::Lang;
use banana_style_launcher::render::{
    Renderer, find_assets_dir, grid_cols_for_size, lib_grid_cols_for_size,
};
use banana_style_launcher::state::{LibraryView, ShelfKind};
use banana_style_launcher::store;
use banana_style_launcher::theme::{AccentId, ThemeMode};
use gizlet_device_input::{Button, Input};
use raylib_sys as rl;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

static STOP_SUPERVISOR: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_supervisor_signal(_sig: libc::c_int) {
    STOP_SUPERVISOR.store(true, Ordering::SeqCst);
}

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

const DIR_BUTTONS: [Button; 4] = [Button::Up, Button::Down, Button::Left, Button::Right];
const REPEAT_INITIAL_DELAY: f32 = 0.34;
const REPEAT_INTERVAL: f32 = 0.095;
const STICK_DEADZONE: f32 = 0.55;

struct CliArgs {
    version_only: bool,
    list_only: bool,
    demo: bool,
    secondary_ui: bool,
    return_app: Option<String>,
    launch_error: Option<String>,
    lang: String,
    width: i32,
    height: i32,
    custom_size: bool,
    capture_dir: Option<PathBuf>,
    capture_store_dir: Option<PathBuf>,
    capture_sizes_dir: Option<PathBuf>,
    no_welcome: bool,
}

fn parse_env_window() -> Option<(i32, i32)> {
    let raw = std::env::var("GIZLET_WINDOW").ok()?;
    let (w, h) = raw.split_once('x').or_else(|| raw.split_once('X'))?;
    let w: i32 = w.trim().parse().ok()?;
    let h: i32 = h.trim().parse().ok()?;
    (w >= 320 && h >= 240).then_some((w, h))
}

fn parse_args() -> CliArgs {
    let env_win = parse_env_window();
    let mut out = CliArgs {
        version_only: false,
        list_only: false,
        demo: false,
        secondary_ui: false,
        return_app: None,
        launch_error: None,
        lang: std::env::var("GIZLET_LANG")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "en".into()),
        width: env_win.map_or(640, |(w, _)| w),
        height: env_win.map_or(480, |(_, h)| h),
        custom_size: env_win.is_some(),
        capture_dir: None,
        capture_store_dir: None,
        capture_sizes_dir: None,
        no_welcome: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--version" | "-V" => out.version_only = true,
            "--list" => out.list_only = true,
            "--demo" => out.demo = true,
            "--secondary-ui" => out.secondary_ui = true,
            "--return-app" => {
                if let Some(v) = it.next() {
                    out.return_app = Some(v);
                }
            }
            "--launch-error" => {
                if let Some(v) = it.next() {
                    out.launch_error = Some(v);
                }
            }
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
            "--capture-sizes" => {
                if let Some(v) = it.next() {
                    out.capture_sizes_dir = Some(PathBuf::from(v));
                    out.demo = true;
                    out.width = 1280;
                    out.height = 720;
                }
            }
            _ => {}
        }
    }
    out
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = parse_args();
    if args.version_only {
        println!("banana-style-launcher {}", env!("BANANA_APP_VERSION"));
        return Ok(());
    }

    let is_capture = args.capture_dir.is_some()
        || args.capture_store_dir.is_some()
        || args.capture_sizes_dir.is_some();

    // Secondary-launch supervisor loop: when opened directly on Gizlet OS without GIZLET_HOST_SOCK
    // (pressing A in Apps or Store), this tiny parent process never opens DRM/EGL or audio; it runs
    // the UI in a child (`--secondary-ui`) so launching any app via `gizlet run <ID>` gets 100% of
    // the display, sound card, and RAM, then brings Banana Style Launcher right back on exit.
    let has_host_sock =
        std::env::var_os(banana_style_launcher::host::ENV_SOCK).is_some_and(|p| !p.is_empty());
    if !args.secondary_ui
        && !args.list_only
        && !args.demo
        && !is_capture
        && !has_host_sock
        && broker_env_present()
        && HostClient::from_broker(None).is_ok()
    {
        return run_secondary_supervisor();
    }

    let boot_t0 = Instant::now();
    let host = if args.secondary_ui {
        match HostClient::from_broker(args.return_app.clone()) {
            Ok(h) => h,
            Err(e) => {
                eprintln!("banana-style-launcher: gizlet broker failed: {e}; entering setup guide");
                HostClient::unconnected(Some(e.to_string()))
            }
        }
    } else if args.demo && !has_host_sock {
        HostClient::standalone(&args.lang)
    } else {
        match HostClient::from_env() {
            Some(Ok(h)) => h,
            Some(Err(e)) => {
                eprintln!(
                    "banana-style-launcher: GIZLET_HOST_SOCK failed: {e}; trying broker fallback"
                );
                match HostClient::from_broker(args.return_app.clone()) {
                    Ok(b) => b,
                    Err(_) => HostClient::unconnected(Some(e.to_string())),
                }
            }
            None if args.demo => HostClient::standalone(&args.lang),
            None => match HostClient::from_broker(args.return_app.clone()) {
                Ok(b) => b,
                Err(_) => HostClient::unconnected(None),
            },
        }
    };

    if args.list_only {
        return print_summary(host);
    }

    let persist = !is_capture && !host.is_standalone();
    let mut app = LauncherApp::new(host, persist, args.no_welcome || is_capture);
    if let Some(err) = args.launch_error {
        app.toast(err, true);
    }
    let assets_dir = find_assets_dir();

    // Background public Gizlet Store catalog fetch (works in both Home Launcher and Secondary modes).
    let (picks_tx, picks_rx) = mpsc::channel();
    if !is_capture
        && !app.host.kids_mode()
        && !app.host.is_standalone()
        && !app.host.is_unconnected()
    {
        std::thread::spawn(move || {
            let mut wait = Duration::from_secs(2);
            loop {
                if let Ok(found) = store::fetch_picks(48) {
                    let _ = picks_tx.send(found);
                    return;
                }
                std::thread::sleep(wait);
                wait = (wait * 2).min(Duration::from_secs(60));
            }
        });
    }

    // Background `gizlet store updates` check for Secondary mode (never blocks cold startup).
    let (updates_tx, updates_rx) = mpsc::channel();
    if !is_capture && app.host.is_secondary() {
        let utx = updates_tx.clone();
        std::thread::spawn(move || {
            if let Ok(ids) = fetch_store_updates() {
                let _ = utx.send(ids);
            }
        });
    }

    let (store_act_tx, store_act_rx) = mpsc::channel::<store::StoreActionUpdate>();
    let (store_icon_tx, store_icon_rx) = mpsc::channel::<(String, String)>();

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
            flags |= rl::ConfigFlags::FLAG_WINDOW_RESIZABLE as u32
                | rl::ConfigFlags::FLAG_WINDOW_HIGHDPI as u32;
        }
    }

    let (init_w, init_h) = if KMS {
        (0, 0)
    } else {
        (args.width, args.height)
    };
    let batch_count = std::env::var("BANANA_BATCH")
        .ok()
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(if KMS { 48 } else { 1 })
        .max(1);

    let mut device_batch: Option<Box<rl::rlRenderBatch>> = None;
    unsafe {
        let quiet = std::env::var_os("GIZLET_QUIET_LOGS").is_some_and(|v| v == "1");
        rl::SetTraceLogLevel(if KMS && !quiet {
            rl::TraceLogLevel::LOG_INFO as i32
        } else {
            rl::TraceLogLevel::LOG_ERROR as i32
        });
        rl::SetConfigFlags(flags);
        rl::InitWindow(init_w, init_h, c"Banana Style Launcher".as_ptr());
        if !rl::IsWindowReady() || rl::rlGetShaderIdDefault() == 0 {
            eprintln!("banana-style-launcher: could not open display window");
            return Err("could not open display window".into());
        }
        if KMS {
            rl::SetTraceLogLevel(rl::TraceLogLevel::LOG_ERROR as i32);
        } else if !hidden {
            rl::SetWindowMinSize(360, 360);
        }
        // Rotating render batch prevents Mali-G31 / Panfrost mid-frame VBO stalls
        // whenever texture/font/shape switches flush the batch mid-frame.
        if KMS || batch_count > 1 {
            let mut batch = Box::new(rl::rlLoadRenderBatch(batch_count, 1024));
            rl::rlSetRenderBatchActive(batch.as_mut());
            device_batch = Some(batch);
        }
        rl::SetExitKey(0);
        rl::SetTargetFPS(60);
    }

    let mut sounds = SoundBank::load(&assets_dir.join("sounds"), !is_capture);
    let mut renderer = Renderer::with_initial_app(assets_dir.clone(), Some(&app));

    let (init_sw, init_sh) = unsafe { (rl::GetScreenWidth().max(1), rl::GetScreenHeight().max(1)) };
    eprintln!(
        "banana-style-launcher v{} mode={} screen={}x{} assets={} ready={}ms",
        env!("BANANA_APP_VERSION"),
        app.host.mode().as_str(),
        init_sw,
        init_sh,
        assets_dir.display(),
        boot_t0.elapsed().as_millis()
    );

    if let Some(sizes_dir) = args.capture_sizes_dir {
        let res = capture_multi_sizes(&mut app, &mut renderer, &sizes_dir);
        cleanup(renderer, sounds, device_batch);
        return res;
    }

    if let Some(store_dir) = args.capture_store_dir {
        let shots_dir = store_dir.join("screenshots");
        let res =
            capture_store_screenshots(&mut app, &mut renderer, &shots_dir, args.width, args.height)
                .and_then(|()| render_store_art(&assets_dir, &store_dir));
        cleanup(renderer, sounds, device_batch);
        return res;
    }

    if let Some(dir) = args.capture_dir {
        let res = capture_store_screenshots(&mut app, &mut renderer, &dir, args.width, args.height);
        cleanup(renderer, sounds, device_batch);
        return res;
    }

    let perf_log = std::env::var_os("BANANA_PERF_LOG").is_some_and(|v| v == "1");
    let mut frame_ms_samples: Vec<f32> = Vec::with_capacity(120);
    let mut input = Input::default();
    let mut prev_stick_dir = [false; 4];
    let mut dir_hold_timer = [0.0f32; 4];
    let mut last_time = unsafe { rl::GetTime() };
    // Prime input state & brief return-from-app debounce so buttons held when exiting
    // a launched game (e.g. B / FN) never trigger accidental actions on frame 1.
    let _ = input.read(last_time);
    let mut input_guard = if args.return_app.is_some() {
        0.22f32
    } else {
        0.10f32
    };
    let mut last_sysfs_poll = Instant::now();

    while !app.should_exit && !unsafe { rl::WindowShouldClose() } {
        let frame_t0 = Instant::now();
        let now = unsafe { rl::GetTime() };
        let dt = ((now - last_time) as f32).clamp(0.001, 0.1);
        last_time = now;

        let (sw, sh) = unsafe { (rl::GetScreenWidth().max(1), rl::GetScreenHeight().max(1)) };
        app.grid_cols = grid_cols_for_size(sw, sh);
        app.lib_grid_cols = lib_grid_cols_for_size(sw, sh);
        app.other_audio = other_audio.playing();
        app.tick(dt);
        sounds.update_bgm(app.saved.bgm, app.other_audio);

        if app.host.is_secondary() && last_sysfs_poll.elapsed() >= Duration::from_secs(3) {
            if let Some(st) = app.host.refresh_broker_status() {
                app.status = st;
            }
            last_sysfs_poll = Instant::now();
        }

        if let Ok(found) = picks_rx.try_recv() {
            // Spawn a single background icon-cache worker for uninstalled Store apps.
            let missing: Vec<(String, String)> = found
                .iter()
                .filter(|p| p.cached_icon_path.is_none())
                .filter_map(|p| p.icon_url.clone().map(|u| (p.id.clone(), u)))
                .collect();
            app.set_store_picks(found);
            if !missing.is_empty() {
                let itx = store_icon_tx.clone();
                std::thread::spawn(move || {
                    for (id, url) in missing {
                        if let Some(path) = store::download_pick_icon(&id, &url)
                            && itx.send((id, path)).is_err()
                        {
                            break;
                        }
                    }
                });
            }
        }
        while let Ok((id, path)) = store_icon_rx.try_recv() {
            app.apply_store_icon_cached(&id, path);
        }
        if let Ok(update_ids) = updates_rx.try_recv() {
            app.apply_store_updates(&update_ids);
        }
        while let Ok(upd) = store_act_rx.try_recv() {
            let installed_ok = matches!(
                upd,
                store::StoreActionUpdate::Done(store::StoreActionResult::Installed { .. })
            );
            app.apply_store_action_update(upd);
            if installed_ok && app.host.is_secondary() {
                let utx = updates_tx.clone();
                std::thread::spawn(move || {
                    if let Ok(ids) = fetch_store_updates() {
                        let _ = utx.send(ids);
                    }
                });
            }
        }
        if let Some((repo, upgrade_id, label)) = app.pending_store_action.take() {
            let tx = store_act_tx.clone();
            let prog_tx = store_act_tx.clone();
            let prog_label = label.clone();
            std::thread::spawn(move || {
                let res = store::broker_install_or_upgrade_streaming(
                    &repo,
                    upgrade_id.as_deref(),
                    &label,
                    move |detail| {
                        let _ = prog_tx.send(store::StoreActionUpdate::Progress {
                            label: prog_label.clone(),
                            detail,
                        });
                    },
                );
                let _ = tx.send(store::StoreActionUpdate::Done(res));
            });
        }

        let frame = input.read(now);
        let mut presses = frame.presses;
        let mut held = frame.mapped.buttons;

        // Suppress residual button presses briefly on cold boot / return from launched game.
        if input_guard > 0.0 {
            input_guard = (input_guard - dt).max(0.0);
            presses.fill(false);
            held.fill(false);
        }

        // Left analog stick doubles as D-pad navigation with clean edge detection.
        let (sx, sy) = frame.mapped.sticks[0];
        let stick_dir = [
            sy < -STICK_DEADZONE,
            sy > STICK_DEADZONE,
            sx < -STICK_DEADZONE,
            sx > STICK_DEADZONE,
        ];
        for (i, &btn) in DIR_BUTTONS.iter().enumerate() {
            if stick_dir[i] {
                held[btn as usize] = true;
                if !prev_stick_dir[i] {
                    presses[btn as usize] = true;
                }
            }
        }
        prev_stick_dir = stick_dir;

        // Held directional key-repeat for fast browsing across long shelves and lists.
        for (i, &btn) in DIR_BUTTONS.iter().enumerate() {
            if presses[btn as usize] {
                dir_hold_timer[i] = REPEAT_INITIAL_DELAY;
            } else if held[btn as usize] {
                dir_hold_timer[i] -= dt;
                if dir_hold_timer[i] <= 0.0 {
                    presses[btn as usize] = true;
                    dir_hold_timer[i] = REPEAT_INTERVAL;
                }
            } else {
                dir_hold_timer[i] = 0.0;
            }
        }

        for btn in ALL_BUTTONS {
            if presses[btn as usize] {
                app.on_button(btn);
            }
        }

        let sfx_on = app.sounds_enabled();
        let other = app.other_audio;
        for cue in app.pending_cues.drain(..) {
            sounds.play(cue, sfx_on, other);
        }

        if app.should_exit {
            break;
        }

        renderer.draw_frame(&app, sw, sh);

        if perf_log {
            frame_ms_samples.push(frame_t0.elapsed().as_secs_f32() * 1000.0);
            if frame_ms_samples.len() >= 120 {
                log_perf_samples(&mut frame_ms_samples);
            }
        }
    }

    if perf_log && !frame_ms_samples.is_empty() {
        log_perf_samples(&mut frame_ms_samples);
    }

    app.save_if_enabled();
    if let Some(launch_id) = app.secondary_launch_id.take()
        && let Err(e) = write_secondary_launch_request(&launch_id)
    {
        eprintln!("banana-style-launcher: cannot write launch handoff for {launch_id}: {e}");
    }
    let exit_code = app.exit_code;
    cleanup(renderer, sounds, device_batch);
    if exit_code != 0 {
        std::process::exit(exit_code);
    }
    Ok(())
}

/// Lightweight parent loop for direct secondary launch on Gizlet OS (when opened via A/Open
/// without `GIZLET_HOST_SOCK`). Keeps DRM/EGL and audio completely closed in the parent so
/// `gizlet run <ID>` receives the entire handheld display, sound card, and RAM.
fn run_secondary_supervisor() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        libc::signal(
            libc::SIGTERM,
            handle_supervisor_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGINT,
            handle_supervisor_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGHUP,
            handle_supervisor_signal as *const () as libc::sighandler_t,
        );
    }
    let exe = std::env::current_exe()?;
    let passthrough: Vec<String> = std::env::args().skip(1).collect();
    let mut return_app: Option<String> = None;
    let mut launch_error: Option<String> = None;

    loop {
        if STOP_SUPERVISOR.load(Ordering::SeqCst) {
            return Ok(());
        }
        clear_secondary_launch_request();
        let mut ui = Command::new(&exe);
        ui.args(&passthrough).arg("--secondary-ui");
        if let Some(ref app_id) = return_app {
            ui.args(["--return-app", app_id]);
        }
        if let Some(ref err) = launch_error {
            ui.args(["--launch-error", err]);
        }
        let status = ui.status()?;
        launch_error = None;

        if STOP_SUPERVISOR.load(Ordering::SeqCst) {
            return Ok(());
        }
        let Some(target_id) = read_secondary_launch_request() else {
            if let Some(code) = status.code()
                && code != 0
            {
                std::process::exit(code);
            }
            return Ok(());
        };
        clear_secondary_launch_request();

        eprintln!("banana-style-launcher: secondary launch -> gizlet run {target_id}");
        let run_res = Command::new(gizlet_cli())
            .args(["run", &target_id])
            .status();
        return_app = Some(target_id.clone());
        match run_res {
            Ok(s) if s.success() => {}
            Ok(s) => {
                // Non-zero exit can also come from FN/signal quit; only show a toast on genuine errors.
                if let Some(code) = s.code()
                    && code != 0
                    && code != 130
                    && code != 143
                {
                    launch_error = Some(format!("Launch failed ({target_id}, exit {code})"));
                }
            }
            Err(e) => {
                launch_error = Some(format!("Cannot run {target_id}: {e}"));
            }
        }
    }
}

fn cleanup(
    mut renderer: Renderer,
    mut sounds: SoundBank,
    device_batch: Option<Box<rl::rlRenderBatch>>,
) {
    renderer.unload();
    sounds.unload();
    if let Some(batch) = device_batch {
        unsafe {
            rl::rlSetRenderBatchActive(std::ptr::null_mut());
            rl::rlUnloadRenderBatch(*batch);
        }
    }
    unsafe { rl::CloseWindow() };
}

fn log_perf_samples(samples: &mut Vec<f32>) {
    samples.sort_by(f32::total_cmp);
    let n = samples.len();
    let p50 = samples[n / 2];
    let p95 = samples[(n * 95 / 100).min(n - 1)];
    let max = samples[n - 1];
    eprintln!("banana-perf ({n}f): p50={p50:.2}ms p95={p95:.2}ms max={max:.2}ms");
    samples.clear();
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
    if let Some(reason) = app.host.unconnected_reason() {
        println!("unconnected_reason={reason}");
    }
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

fn capture_multi_sizes(
    app: &mut LauncherApp,
    renderer: &mut Renderer,
    dir: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(dir)?;
    app.saved.favorites.insert("io.gizlet.overeaten".into());
    app.saved.favorites.insert("io.gizlet.rustcraft".into());
    app.saved.pinned.insert("io.gizlet.overeaten".into());
    app.shelves =
        banana_style_launcher::state::build_shelves(&app.apps, &app.saved, app.lang(), false);
    let games_idx = app
        .shelves
        .iter()
        .position(|s| s.kind == ShelfKind::Games)
        .unwrap_or(0);
    app.saved.theme = ThemeMode::Dark;
    app.saved.accent = AccentId::Yellow;
    app.shelf_idx = games_idx;
    app.shelf_scroll_from = games_idx as f32;
    app.shelf_scroll_t = 1.0;

    let sizes: [(&str, i32, i32); 5] = [
        ("640x480", 640, 480),
        ("720x720", 720, 720),
        ("1024x768", 1024, 768),
        ("1280x720", 1280, 720),
        ("480x640", 480, 640),
    ];

    for (tag, w, h) in sizes {
        let rt = unsafe { rl::LoadRenderTexture(w, h) };
        app.grid_cols = grid_cols_for_size(w, h);
        app.lib_grid_cols = lib_grid_cols_for_size(w, h);
        for (sname, scr, view) in [
            ("home", Screen::Home, LibraryView::Carousel),
            ("library", Screen::Library, LibraryView::Carousel),
            ("grid", Screen::Library, LibraryView::Grid),
            ("store", Screen::StorePicks, LibraryView::Carousel),
            ("tools", Screen::Tools, LibraryView::Carousel),
            ("about", Screen::AboutBanana, LibraryView::Carousel),
            ("setup", Screen::SetupGuide, LibraryView::Carousel),
        ] {
            app.screen = scr;
            app.saved.library_view = view;
            app.modal = Modal::None;
            app.transition_t = 1.0;
            // Warm glyphs on pass 1, then capture exact clean pass 2 into the RenderTexture2D.
            for _ in 0..2 {
                renderer.prepare_frame(app);
                unsafe { rl::BeginTextureMode(rt) };
                renderer.draw_scene(app, w, h);
                unsafe { rl::EndTextureMode() };
            }
            export_render_texture(rt, &dir.join(format!("{tag}-{sname}.png")))?;
        }
        unsafe { rl::UnloadRenderTexture(rt) };
    }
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
    app.saved.pinned.insert("io.gizlet.overeaten".into());
    app.shelves =
        banana_style_launcher::state::build_shelves(&app.apps, &app.saved, app.lang(), false);
    app.grid_cols = grid_cols_for_size(w, h);
    app.lib_grid_cols = lib_grid_cols_for_size(w, h);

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

    // 6. A-Z / Pinyin Quick Filter & Search screen
    app.modal = Modal::None;
    app.screen = Screen::Home;
    app.on_button(Button::Select);
    app.transition_t = 1.0;
    snap(app, renderer, "06-search-filter.png")?;

    // 7. About BananaOS & Website QR attribution screen
    app.screen = Screen::AboutBanana;
    app.about_tab = 0;
    app.about_qr_github = false;
    snap(app, renderer, "07-about-bananaos.png")?;

    // 8. Library Grid View (All Library in 3-column BananaOS pixel card grid)
    let all_idx = app
        .shelves
        .iter()
        .position(|s| s.kind == ShelfKind::AllApps)
        .unwrap_or(games_idx);
    app.saved.theme = ThemeMode::Dark;
    app.saved.accent = AccentId::Yellow;
    app.saved.library_view = LibraryView::Grid;
    app.shelf_idx = all_idx;
    app.shelf_scroll_from = all_idx as f32;
    app.shelf_scroll_t = 1.0;
    app.screen = Screen::Library;
    app.lib_idx = 0;
    app.lib_scroll_from = 0.0;
    app.lib_scroll_t = 1.0;
    snap(app, renderer, "08-library-grid.png")?;
    app.saved.library_view = LibraryView::Carousel;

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

/// Generates a seamless 512x512 transparent Store card pattern tile (`store/pattern.png`)
/// featuring BananaOS's stepped pixel dot-grid and subtle diamond/cartridge motifs.
/// Designed to tile seamlessly at 128px on cartridge shells and 256px in listing headers
/// over `color = "#F0B429"` (see `gizlet/skill/references/design.md#store-card-art`).
fn export_store_pattern(out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    const DIM: usize = 512;
    let mut px = vec![0u8; DIM * DIM * 4];
    let mut put = |x: usize, y: usize, r: u8, g: u8, b: u8, a: u8| {
        let idx = ((y % DIM) * DIM + (x % DIM)) * 4;
        px[idx] = r;
        px[idx + 1] = g;
        px[idx + 2] = b;
        px[idx + 3] = a;
    };

    // 1. Subtle BananaOS 16x16 stepped pixel dot-grid (dark warm umber at low alpha)
    for y in (0..DIM).step_by(16) {
        for x in (0..DIM).step_by(16) {
            for dy in 0..4 {
                for dx in 0..4 {
                    put(x + dx, y + dy, 0x26, 0x1b, 0x05, 34);
                }
            }
            for dy in 0..4 {
                for dx in 0..4 {
                    put(x + 8 + dx, y + 8 + dy, 0xff, 0xf8, 0xdc, 26);
                }
            }
        }
    }

    // 2. Repeating 128x128 faint pixel cartridge / cross motif (4x4 per 512 tile => seamless)
    for ty in (0..DIM).step_by(128) {
        for tx in (0..DIM).step_by(128) {
            // Subtle pixel frame outline in center of each 128x128 cell
            let ox = tx + 44;
            let oy = ty + 44;
            let sz = 40usize;
            for i in 0..sz {
                for t in 0..4 {
                    put(ox + i, oy + t, 0x26, 0x1b, 0x05, 38);
                    put(ox + i, oy + sz - 4 + t, 0x26, 0x1b, 0x05, 38);
                    put(ox + t, oy + i, 0x26, 0x1b, 0x05, 38);
                    put(ox + sz - 4 + t, oy + i, 0x26, 0x1b, 0x05, 38);
                }
            }
            // Tiny center pixel plus highlight
            for i in 0..12 {
                for t in 0..4 {
                    put(ox + 14 + i, oy + 18 + t, 0xff, 0xf8, 0xdc, 42);
                    put(ox + 18 + t, oy + 14 + i, 0xff, 0xf8, 0xdc, 42);
                }
            }
            // Offset secondary pixel diamond at cell corner (wraps cleanly across 512 border)
            let dx0 = tx + 104;
            let dy0 = ty + 104;
            for (rx, ry) in [
                (8, 0),
                (4, 4),
                (12, 4),
                (0, 8),
                (16, 8),
                (4, 12),
                (12, 12),
                (8, 16),
            ] {
                for py in 0..4 {
                    for px_i in 0..4 {
                        put(dx0 + rx + px_i, dy0 + ry + py, 0x26, 0x1b, 0x05, 32);
                    }
                }
            }
        }
    }

    let img = rl::Image {
        data: px.as_mut_ptr().cast(),
        width: DIM as i32,
        height: DIM as i32,
        mipmaps: 1,
        format: rl::PixelFormat::PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 as i32,
    };
    let c = CString::new(out.to_string_lossy().as_bytes())?;
    let ok = unsafe { rl::ExportImage(img, c.as_ptr()) };
    if !ok {
        return Err(format!("failed to export {}", out.display()).into());
    }
    Ok(())
}

fn render_store_art(assets_dir: &Path, store_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    // Seamless 512x512 transparent Store card pattern tile
    export_store_pattern(&store_dir.join("pattern.png"))?;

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

    // --- 1. Store Icon (512x512 full-bleed 100% opaque square, bold silhouette at 64x64) ---
    // Use purely opaque fills/tints so every edge pixel has alpha = 255 in the exported PNG.
    let icon_dots = make_dot_tile_tex([0x21, 0x3c, 0x40], [0x30, 0x52, 0x57], [0x1a, 0x31, 0x35]);
    let icon_rt = unsafe { rl::LoadRenderTexture(512, 512) };
    unsafe {
        rl::BeginTextureMode(icon_rt);
        rl::ClearBackground(c_hex(0x213c40));
        rl::DrawTexturePro(
            icon_dots,
            rl::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 96.0,
                height: 96.0,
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
        // Solid opaque top sheen and bottom depth bar (edge-to-edge full bleed)
        rl::DrawRectangle(0, 0, 512, 26, c_hex(0x32555a));
        rl::DrawRectangle(0, 486, 512, 26, c_hex(0x16292c));

        // Bold centered raised Banana Yellow focus cartridge sleeve (safe away from rounded corners)
        let (sx, sy, sw, sh) = (80, 52, 352, 408);
        rl::DrawRectangle(sx + 14, sy + 16, sw, sh, c_hex(0x122225));
        rl::DrawRectangle(sx, sy, sw, sh, c_hex(0xf0b429));
        rl::DrawRectangle(sx + 8, sy + 8, sw - 16, 28, c_hex(0xffe68a));
        rl::DrawRectangle(sx + 8, sy + sh - 68, sw - 16, 60, c_hex(0xc98f12));
        rl::DrawRectangleLinesEx(
            rl::Rectangle {
                x: sx as f32,
                y: sy as f32,
                width: sw as f32,
                height: sh as f32,
            },
            10.0,
            c_hex(0xf3eee0),
        );

        // High-contrast dark pixel socket
        let (ix, iy, isz) = (120, 90, 272);
        rl::DrawRectangle(ix, iy, isz, isz, c_hex(0x17161c));
        rl::DrawRectangle(ix + 6, iy + 6, isz - 12, 12, c_hex(0x3a3540));
        rl::DrawRectangleLinesEx(
            rl::Rectangle {
                x: ix as f32,
                y: iy as f32,
                width: isz as f32,
                height: isz as f32,
            },
            8.0,
            c_hex(0xf3eee0),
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
                    x: 140.0,
                    y: 110.0,
                    width: 232.0,
                    height: 232.0,
                },
                rl::Vector2 { x: 0.0, y: 0.0 },
                0.0,
                c_hex(0xffffff),
            );
        }
        let stw = meas("START", 56.0);
        draw_txt("START", 256.0 - stw * 0.5, 384.0, 56.0, c_hex(0x17161c));
        rl::EndTextureMode();
    }
    export_render_texture(icon_rt, &store_dir.join("icon.png"))?;
    unsafe {
        rl::UnloadRenderTexture(icon_rt);
        rl::UnloadTexture(icon_dots);
    }

    // --- 2. Store Cover (1920x1080 16:9 key art — bold & readable even at 640x360) ---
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
        // Edge-to-edge architectural accent bars
        rl::DrawRectangle(0, 0, 1920, 12, c_hex(0xf0b429));
        rl::DrawRectangle(0, 1068, 1920, 12, c_hex(0x234346));

        // Deep Banana teal right-hand showcase mat
        rl::DrawRectangle(872, 68, 976, 944, c_hex(0x1e383d));
        rl::DrawRectangle(876, 72, 968, 12, c_rgba(255, 255, 255, 28));
        rl::DrawRectangle(876, 996, 968, 12, c_rgba(0, 0, 0, 85));
        rl::DrawRectangleLinesEx(
            rl::Rectangle {
                x: 872.0,
                y: 68.0,
                width: 976.0,
                height: 944.0,
            },
            5.0,
            c_hex(0x6e6878),
        );

        // Left hero typography & Banana brand mark (large bold text only so 640x360 stays crisp!)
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
                    y: 120.0,
                    width: 224.0,
                    height: 224.0,
                },
                rl::Vector2 { x: 0.0, y: 0.0 },
                0.0,
                c_hex(0xffffff),
            );
        }
        draw_txt("BANANA", lx, 366.0, 148.0, c_hex(0xf0b429));
        draw_txt("STYLE", lx, 502.0, 148.0, c_hex(0xf1ede2));
        draw_txt("LAUNCHER", lx, 642.0, 92.0, c_hex(0xe8e2d3));

        // Signature two-tone progress bar
        rl::DrawRectangle(lx as i32, 774, 672, 18, c_hex(0x2e2b33));
        rl::DrawRectangle(lx as i32, 774, 280, 18, c_hex(0xf0b429));
        rl::DrawRectangle(lx as i32, 774, 280, 5, c_hex(0xffe68a));

        // 2 bold high-contrast badges (readable even at 640x360)
        let badges: [(&str, u32, u32, u32); 2] = [
            ("DARK & LIGHT", 0xf0b429, 0x17161c, 0xffe68a),
            ("7 ACCENTS", 0x262219, 0xf1ede2, 0x45403d),
        ];
        let mut bx = lx;
        for (label, bg, fg, hi) in badges {
            let bw = meas(label, 42.0) + 56.0;
            let bh = 78.0f32;
            let by = 840.0f32;
            rl::DrawRectangle(
                bx as i32 + 6,
                by as i32 + 7,
                bw as i32,
                bh as i32,
                c_rgba(0, 0, 0, 125),
            );
            rl::DrawRectangle(bx as i32, by as i32, bw as i32, bh as i32, c_hex(bg));
            rl::DrawRectangle(bx as i32 + 4, by as i32 + 4, bw as i32 - 8, 9, c_hex(hi));
            rl::DrawRectangleLinesEx(
                rl::Rectangle {
                    x: bx,
                    y: by,
                    width: bw,
                    height: bh,
                },
                4.0,
                c_hex(0xe8e2d3),
            );
            draw_txt(label, bx + 28.0, by + 18.0, 42.0, c_hex(fg));
            bx += bw + 24.0;
        }

        // Right layered handheld screens (Light peeking behind + Dark prominent in front)
        if let Some(lt) = shot_light {
            let (fx, fy, fw, fh) = (1236, 114, 568, 426);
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
            let (fx, fy, fw, fh) = (944, 336, 768, 576);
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
