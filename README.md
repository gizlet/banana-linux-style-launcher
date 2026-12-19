<p align="center">
  <img src="store/icon.png" alt="Banana Style Launcher Icon" width="128" />
</p>

# Banana Style Launcher · 香蕉像素启动器

<p align="center">
  <img src="store/cover.png" alt="Banana Style Launcher Cover" width="760" />
</p>

A full-featured **BananaOS-inspired pixel-art launcher** for [Gizlet OS](https://github.com/gizlet/os), styled after [BananaOS (BananaLinux)](https://bananaos-cfw.dev).

Built in Rust + `raylib-sys` 6 + `gizlet-device-input`, it works in **two seamless modes**:

1. **Direct Secondary Launch (`二次启动`, instant out of the box)** — Press **A (Open)** directly from Gizlet OS's built-in Home or Store without setting it as your Home Screen first. Uses Gizlet OS's official app broker (`gizlet list`, `gizlet run <ID>`, `gizlet store updates|install|upgrade`, `gizlet network site`), enriches every installed app with its real `manifest.json` localized names and aspect-fitted `icon.png`, caches real Store icons locally, streams live Store install/update progress, reads Linux sysfs battery/network/backlight/Wi-Fi-signal status, and uses a lightweight parent supervisor (with return-from-app input debounce) so launching any app gives it 100% of DRM/KMS/EGL, audio, and RAM before bringing Banana Style Launcher right back on exit.
2. **Full Home Screen Replacement (`设为主屏启动器`, `GIZLET_HOST_SOCK`)** — Select **Set as home launcher** in App Details (Gizlet OS v0.19.0+) to unlock all 8 host-proxy permissions: flat session handoffs, `return_context` focus restoration, live `status.changed` / `downloads.changed` / `now_playing.changed` events, volume/brightness/sleep controls, External Files, Save Vault, Storage & Apps management, Preview mode, and Kids Mode.

## Screenshots

| Dark Home | Library Carousel | Library Grid View | Light Theme |
| --- | --- | --- | --- |
| ![Dark Home](store/screenshots/01-home-dark.png) | ![Library Carousel](store/screenshots/02-library.png) | ![Library Grid View](store/screenshots/08-library-grid.png) | ![Light Theme](store/screenshots/03-home-light.png) |

| Device Tools Hub | START Quick Menu | A–Z Quick Filter | About BananaOS |
| --- | --- | --- | --- |
| ![Device Tools Hub](store/screenshots/04-tools-hub.png) | ![START Quick Menu](store/screenshots/05-quick-menu.png) | ![A–Z Quick Filter](store/screenshots/06-search-filter.png) | ![About BananaOS](store/screenshots/07-about-bananaos.png) |

## Attribution & License Compliance

This project is an independent Gizlet OS launcher inspired by **BananaOS (BananaLinux)**:

- Website: <https://bananaos-cfw.dev>
- Repository: <https://github.com/Bananalinux/BananaLinux>

Curated pixel fonts, sound effects, brand sprites, icons, and colour palettes from BananaLinux are included strictly under their original MIT, SIL OFL 1.1, and CC0 1.0 licenses (GPL and unlicensed icon packs are excluded). Full attribution and scannable QR links to BananaOS are presented on first launch and anytime from the **About BananaOS** screen. See [THIRD_PARTY.md](THIRD_PARTY.md), [ASSETS.md](ASSETS.md), and `licenses/`.

## Capabilities

| Capability / Permission | How It Works |
| --- | --- |
| Direct Secondary Launch (`GIZLET_BROKER`) | Lists real installed apps via `gizlet list`, enriches localized names & real icons from read-only package folders, checks `gizlet store updates`, installs/upgrades via `gizlet store install/upgrade`, and launches apps cleanly via parent supervisor + `gizlet run <ID>` |
| `apps.read` | Smart non-empty shelves (All Library, Favorites, Recent, Games, Apps, dynamic Platforms, Services), Carousel & Grid views (`L2`), Pin to Front & Hide Apps (`X`), Recent/A–Z/Installed sorting (`R2`), English A–Z + Chinese Pinyin initial search |
| `apps.launch` | Flat session handoff (`apps.launch`), background audio resume (`apps.resume`), and `return_context.app_id` focus restoration |
| `status.read` | Live status bar (Wi-Fi, battery %, charging, downloads badge, music note) + live events (`status.changed`, `downloads.changed`, `now_playing.changed`) or sysfs/procfs polling in Secondary Mode |
| `system.open` | BananaOS 6-card System Settings hub, Store / Updates / Detail, App & Service Details, Profiles, Power, System Home |
| `device.control` | START Quick Menu (volume, mute, brightness, sleep), Now Playing media controls, cancel Store downloads |
| `fs.external` | Device Tools → External Files (browse TF2/USB volumes, create folder, delete, install `.gzl`) |
| `saves.manage` | Device Tools → Save Vault & App Options (`saves.list`, zip export to `/home/backups/`, import, clear) |
| `packages.manage` | Device Tools → Storage & Apps (`packages.storage`, `packages.install_local`, `packages.uninstall`) |
| 4-Tab Gizlet Store Browser | Live catalog via `gizlet network site` + `curl` with All / Games / Apps / Updates tabs, persistent Store icon cache (`device_icon_url`), streaming install/update progress, and one-button open/install/update |
| `/run/gizlet/app.sock` | Background audio etiquette (`other-audio on/off`) with BananaOS MIT pixel WAV SFX and optional synthesized 8-bit chiptune menu BGM |

## Display Adaptation & Handheld Performance

- **Multi-Aspect Adaptive Layout**: Opens at native panel resolution on Gizlet OS (`InitWindow(0, 0, ...)`) and dynamically reads `GetScreenWidth()` / `GetScreenHeight()` every frame — adapting seamlessly across **640×480** (R36S), **720×720** (square), **1024×768** (R36MAX2), **1280×720** (16:9 widescreen with 7-slot carousel & 4-column grid), and **480×640** (portrait with 3-slot carousel & 2-column grid).
- **Mali-G31 / Panfrost 60 FPS Tuning**:
  - Allocates a 48-buffer rotating `rlLoadRenderBatch(48, 1024)` on KMS so mid-frame texture/font flushes avoid Panfrost VBO synchronization stalls.
  - Loads pixel fonts once into memory (`LoadFontFromMemory`) and pre-seeds all installed app names before building the CJK atlas once at boot (zero mid-frame SquashFS re-reads).
  - Bakes the 4×4 dot-grid backdrop and QR codes into point-filtered GPU textures (1 draw call per frame).
  - Set `BANANA_PERF_LOG=1` to log per-120-frame p50/p95/max timings to stderr.

## Local Development & Testing

### 1. Run with `gizlet host mock` (Home Launcher mode)

Build `gizlet-cli` from [gizlet/os](https://github.com/gizlet/os) (`cargo build --release --bin gizlet-cli` in `launcher/`), then start the mock proxy:

```sh
gizlet host mock --socket /tmp/gizlet-host.sock --mode launcher --grant all
```

Run Banana Style Launcher against it in another terminal:

```sh
GIZLET_HOST_SOCK=/tmp/gizlet-host.sock cargo run --locked --release
# Or inspect without opening a window:
GIZLET_HOST_SOCK=/tmp/gizlet-host.sock cargo run --locked --release -- --list
```

Test edge cases directly with mock flags: `--mode preview`, `--kids`, `--grant apps.read,status.read`, `--decline`, `--lock-out`, or test Secondary Mode with `GIZLET_CLI=/path/to/mock-gizlet GIZLET_APPS_DIR=/path/to/apps`.

### 2. Standalone Preview, Store Artwork & Multi-Resolution Checks

```sh
cargo run --locked --release -- --demo --width 1024 --height 768
GIZLET_WINDOW=1280x720 cargo run --locked --release -- --demo --lang zh-CN
./store/capture.sh
```

### 3. Unit Tests & Lint

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
./scripts/dev.sh test
```

## Packaging for Gizlet OS (ARM64)

Needs `zig`, Rust target `aarch64-unknown-linux-gnu`, Python 3.11+ (override with `PYTHON=/path/to/python3.12` on macOS), and Gizlet runtime 1's `libraylib.so` (built in `gizlet/os` with `bazel build --config=r36s //runtime:raylib`):

```sh
GIZLET_RAYLIB_LIB=/path/to/runtime/lib ./scripts/dev.sh package
```

This outputs `dist/io.gizlet.banana-style-launcher-<version>-aarch64-unknown-linux-gnu-lite.gzl` containing `manifest.json` (Schema 3 with `icon`, `platform`, and `permissions`), `CHECKSUMS`, `icon.png`, offline detail art (`cover.png`, `screenshots/`, `about/`), `assets/`, and `licenses/`.

## Target Platforms (Why No Web Package)

Banana Style Launcher targets **Gizlet OS (`aarch64-unknown-linux-gnu`)** exclusively. As a native handheld launcher communicating with Gizlet OS's app broker (`GIZLET_BROKER`), host proxy (`GIZLET_HOST_SOCK`), `/run/gizlet/app.sock`, and native KMS/DRM display handoff, it cannot run inside a browser (`wasm32-unknown-emscripten` is not applicable). On macOS and Linux desktops, run it against `gizlet host mock` or with `--demo`.

## Controls

| Button | Action |
| --- | --- |
| D-Pad / Left Stick / L1 / R1 | Move shelves, apps, grid cards, tabs, accents, or menu rows (held directions auto-repeat) |
| A | Open shelf, launch/resume app, install/update Store app, confirm action |
| B | Back / close overlay / exit in Secondary or Preview mode |
| X | Home: resume Now Playing or quick launch · Library: App Options · About: switch QR |
| Y | Home: toggle Dark/Light theme · Library: toggle Favorite |
| L2 / R2 | Library: toggle Carousel/Grid & cycle Sort · Store/Search: switch filter tab |
| SELECT | Open A–Z quick filter & scoped search |
| START | Open Quick Menu (View/Sort, Volume, Brightness, Theme, Accent, Language, Sounds, Device Tools, Home Setup Guide) |
