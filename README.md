<p align="center">
  <img src="store/icon.png" alt="Banana Style Launcher Icon" width="128" />
</p>

# Banana Style Launcher · 香蕉像素启动器

<p align="center">
  <img src="store/cover.png" alt="Banana Style Launcher Cover" width="760" />
</p>

A comprehensive, full-featured **custom home-screen launcher example** for [Gizlet OS](https://github.com/gizlet/os) (requires **Gizlet OS v0.19.0+**), styled after [BananaOS (BananaLinux)](https://bananaos-cfw.dev).

Built in Rust + `raylib-sys` 6 + `gizlet-device-input`, it demonstrates every capability available to a `subcategories = ["launcher"]` Gizlet — all 8 host-proxy permissions, graceful Setup Guide when launched directly from Apps before permissions are enabled, session handoffs, `return_context` focus restoration, `preview` & `kids_mode` compliance, public Store API discovery, adaptive multi-screen rendering, Mali-G31 / Panfrost 60 FPS tuning, and background audio etiquette — wrapped in BananaOS's crisp pixel-art aesthetic.

## Screenshots

| Dark Home | Library View | Light Theme |
| --- | --- | --- |
| ![Dark Home](store/screenshots/01-home-dark.png) | ![Library View](store/screenshots/02-library.png) | ![Light Theme](store/screenshots/03-home-light.png) |

| Device Tools Hub | START Quick Menu | A–Z Quick Filter |
| --- | --- | --- |
| ![Device Tools Hub](store/screenshots/04-tools-hub.png) | ![START Quick Menu](store/screenshots/05-quick-menu.png) | ![A-Z Quick Filter](store/screenshots/06-search-filter.png) |

<p align="center">
  <img src="store/screenshots/07-about-bananaos.png" alt="About BananaOS & Credits" width="480" />
</p>

## Attribution & License Compliance

This project is an independent Gizlet OS launcher example inspired by **BananaOS (BananaLinux)**:

- Website: <https://bananaos-cfw.dev>
- Repository: <https://github.com/Bananalinux/BananaLinux>

Curated pixel fonts, sound effects, brand sprites, icons, and colour palettes from BananaLinux are included strictly under their original MIT, SIL OFL 1.1, and CC0 1.0 licenses (GPL and unlicensed icon packs are excluded). Full attribution and scannable QR links to BananaOS are presented on first launch and anytime from the **About BananaOS** screen. See [THIRD_PARTY.md](THIRD_PARTY.md), [ASSETS.md](ASSETS.md), and `licenses/`.

## Capabilities Demonstrated

| Permission / Interface | Where it is used |
| --- | --- |
| `apps.read` | Home shelves (Favorites, Recent, Games, Apps, dynamic Platforms, Services), Library view, A–Z Search |
| `apps.launch` | Launch apps (`apps.launch`), resume background audio apps (`apps.resume`), return focus via `return_context.app_id` |
| `status.read` | Live status bar (Wi-Fi, battery %, charging, volume, downloads badge, music note) + live events (`status.changed`, `downloads.changed`, `now_playing.changed`) |
| `system.open` | BananaOS 6-card System Settings hub, Store / Search / Updates / Detail, App & Service Details, Profiles, Power, System Home |
| `device.control` | START Quick Menu (volume, mute, brightness, sleep), Now Playing media controls, cancel Store downloads |
| `fs.external` | Device Tools → External Files (browse TF2/USB volumes, create folder, delete, install `.gzl`) |
| `saves.manage` | Device Tools → Save Vault & App Options (`saves.list`, zip export to `/home/backups/`, import, clear) |
| `packages.manage` | Device Tools → Storage & Apps (`packages.storage`, `packages.install_local`, `packages.uninstall`) |
| Public Store API | Live Store Picks shelf via `gizlet network site` + `curl` (no permission required) |
| `/run/gizlet/app.sock` | Background audio etiquette (`other-audio on/off`) with BananaOS pixel WAV SFX |

## Display Adaptation & Handheld Performance

- **Multi-Aspect Adaptive Layout**: Opens at native panel resolution on Gizlet OS (`InitWindow(0, 0, ...)`) and dynamically reads `GetScreenWidth()` / `GetScreenHeight()` every frame — adapting seamlessly across **640×480** (R36S), **720×720** (square), **1024×768** (R36MAX2), **1280×720** (16:9 widescreen with 7-slot carousel), and **480×640** (portrait with 3-slot carousel and 2×3 card hubs).
- **Mali-G31 / Panfrost 60 FPS Tuning**:
  - Allocates a 48-buffer rotating `rlLoadRenderBatch(48, 1024)` on KMS so mid-frame texture/font flushes avoid Panfrost VBO synchronization stalls.
  - Loads pixel fonts once into memory (`LoadFontFromMemory`) and pre-seeds all installed app names before building the CJK atlas once at boot (zero mid-frame SquashFS re-reads).
  - Bakes the 4×4 dot-grid backdrop and QR codes into point-filtered GPU textures (1 draw call per frame).
  - Set `BANANA_PERF_LOG=1` to log per-120-frame p50/p95/max timings to stderr.
- **Zero-Crash First Open**: Opening the app directly from **Apps** (before granting permissions or setting it as the home screen) enters an interactive **Setup Guide & Live Theme/Accent Preview** instead of exiting with an error.

## Local Development & Testing

### 1. Run with `gizlet host mock` (recommended)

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

Test edge cases directly with mock flags: `--mode preview`, `--kids`, `--grant apps.read,status.read`, `--decline`, `--lock-out`, or without `GIZLET_HOST_SOCK` to verify the Setup Guide.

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

Banana Style Launcher targets **Gizlet OS (`aarch64-unknown-linux-gnu`)** exclusively. Because a custom home-screen launcher communicates with Gizlet OS's root host proxy over the local Unix socket `GIZLET_HOST_SOCK`, listens on `/run/gizlet/app.sock` for background audio, and hands display ownership to native applications and system pages, it cannot run inside a browser (`wasm32-unknown-emscripten` is not applicable). On macOS and Linux desktops, run it against `gizlet host mock` or with `--demo`.

## Controls

| Button | Action |
| --- | --- |
| D-Pad / Left Stick / L1 / R1 | Move shelves, apps, tabs, accents, or menu rows (held directions auto-repeat) |
| A | Open shelf, launch/resume app, confirm action |
| B | Back / close overlay / exit Setup or Preview mode |
| X | Home: resume Now Playing or quick launch · Library: App Options · Setup: About · About: switch QR |
| Y | Home & Setup: toggle Dark / Light theme · Library: toggle Favorite |
| SELECT | Open A–Z Quick Filter / Search |
| START | Open Quick Menu & Controls |
| Hold SELECT (1s on boot/return) / FN → Quit | Return to Gizlet OS built-in home screen |

## License

MIT — see [LICENSE](LICENSE) and [THIRD_PARTY.md](THIRD_PARTY.md).
