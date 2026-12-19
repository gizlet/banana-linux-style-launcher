# Banana Style Launcher

A comprehensive, full-featured **custom home-screen launcher example** for [Gizlet OS](https://github.com/gizlet/os), styled after [BananaOS (BananaLinux)](https://bananaos-cfw.dev).

Built in Rust + `raylib-sys` 6 + `gizlet-device-input`, it demonstrates every capability available to a `subcategories = ["launcher"]` Gizlet — all 8 host-proxy permissions, session handoffs, `return_context` focus restoration, `preview` & `kids_mode` compliance, public Store API discovery, and background audio etiquette — wrapped in BananaOS's crisp pixel-art aesthetic.

## Attribution & License Compliance

This project is an independent Gizlet OS launcher example inspired by **BananaOS (BananaLinux)**:

- Website: <https://bananaos-cfw.dev>
- Repository: <https://github.com/Bananalinux/BananaLinux>

Curated pixel fonts, sound effects, brand sprites, icons, and colour palettes from BananaLinux are included strictly under their original MIT, SIL OFL 1.1, and CC0 1.0 licenses (GPL and unlicensed icon packs are excluded). Full attribution and scannable QR links to BananaOS are presented on first launch and anytime from the **About BananaOS** screen. See [THIRD_PARTY.md](THIRD_PARTY.md) and `licenses/`.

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

Test edge cases directly with mock flags: `--mode preview`, `--kids`, `--grant apps.read,status.read`, `--decline`, `--lock-out`.

### 2. Standalone Preview & Automated Store Screenshots

```sh
cargo run --locked --release -- --demo --width 1024 --height 768
cargo run --locked --release -- --demo --lang zh-CN
cargo run --locked --release -- --capture store/screenshots
```

### 3. Unit Tests & Lint

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
./scripts/dev.sh test
```

## Packaging for Gizlet OS (ARM64)

Needs `zig`, Rust target `aarch64-unknown-linux-gnu`, Python 3.11+, and Gizlet runtime 1's `libraylib.so` (built in `gizlet/os` with `bazel build --config=r36s //runtime:raylib`):

```sh
GIZLET_RAYLIB_LIB=/path/to/runtime/lib ./scripts/dev.sh package
```

This outputs `dist/io.gizlet.banana-style-launcher-<version>-aarch64-unknown-linux-gnu-lite.gzl` with `manifest.json` (including `permissions`), `CHECKSUMS`, bundled `assets/`, and `licenses/`.

## Target Platforms (Why No Web Package)

Banana Style Launcher targets **Gizlet OS (`aarch64-unknown-linux-gnu`)** exclusively. Because a custom home-screen launcher communicates with Gizlet OS's root host proxy over the local Unix socket `GIZLET_HOST_SOCK`, listens on `/run/gizlet/app.sock` for background audio, and hands display ownership to native applications and system pages, it cannot run inside a browser (`wasm32-unknown-emscripten` is not applicable). On macOS and Linux desktops, run it against `gizlet host mock` or with `--demo`.

## Controls

| Button | Action |
| --- | --- |
| D-Pad / L1 / R1 | Move shelves, apps, tabs, or menu rows |
| A | Open shelf, launch/resume app, confirm action |
| B | Back / close overlay |
| X | Home: resume Now Playing or quick launch · Library: App Options · About: switch QR |
| Y | Home: toggle Dark / Light theme · Library: toggle Favorite |
| SELECT | Open A–Z Quick Filter / Search |
| START | Open Quick Menu & Controls |
| Hold SELECT (1s on boot/return) / FN → Quit | Return to Gizlet OS built-in home screen |

## License

MIT — see [LICENSE](LICENSE) and [THIRD_PARTY.md](THIRD_PARTY.md).
