# AGENTS.md — Banana Style Launcher

This repository (`gizlet/banana-linux-style-launcher`) is an official full-featured **custom home-screen launcher example** (`subcategories = ["launcher"]`) for Gizlet OS, styled after [BananaOS (BananaLinux)](https://bananaos-cfw.dev).

## Architecture

- `src/host.rs`: Gizlet OS Host Proxy client (`GIZLET_HOST_SOCK`, JSON lines) implementing all 28 RPC methods across all 8 permissions (`apps.read`, `apps.launch`, `status.read`, `system.open`, `device.control`, `fs.external`, `saves.manage`, `packages.manage`) plus a `--demo` / `--capture` standalone backend.
- `src/app.rs`: Pure-Rust UI state machine and input controller (Home shelves, Library, A–Z Search, Store Picks, Device Tools 6-card hub, External Files, Save Vault, Storage & Packages, Downloads, Now Playing, System Settings 6-card hub, START Quick Menu, App Options modal, first-run Welcome attribution modal, About BananaOS & Credits).
- `src/render.rs`: Low-vertex BananaOS pixel renderer on `raylib-sys` 6 (baked 4×4 repeating dot-grid tile, dual OFL pixel fonts `PixelifySans-Medium` + `fusion-pixel-12px` with pre-baked glyph atlas and pre-frame dynamic glyph learning, responsive layout for 640×480 / 720×720 / 1024×768).
- `src/theme.rs`: Exact BananaOS Dark & Light palettes + 7 accent presets + WCAG contrast ink helpers.
- `src/state.rs`: Persistent preferences (`GIZLET_SAVE_DIR/banana-launcher-state.json`) and shelf grouping.
- `src/audio.rs`: `/run/gizlet/app.sock` background audio listener (`other-audio on/off`) and BananaOS MIT `.wav` UI sound bank.
- `src/store.rs`: Public Gizlet Store catalog client (`gizlet network site` + `curl`).
- `src/qr.rs`: Pure-Rust QR code bitmap builder for BananaOS website & GitHub links.

## Development & Verification

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
./scripts/dev.sh test
./store/capture.sh                 # regenerates icon, cover, and 6 screenshots
```

Test against Gizlet OS's mock host proxy:

```sh
gizlet host mock --socket /tmp/gizlet-host.sock --mode launcher --grant all
GIZLET_HOST_SOCK=/tmp/gizlet-host.sock cargo run --locked --release
GIZLET_HOST_SOCK=/tmp/gizlet-host.sock cargo run --locked --release -- --list
```

## Rules

- Keep `manifest.json` `permissions` (written by `scripts/pack.py`) identical to `gizlet.toml`.
- Never launch games directly as child processes: always hand off via `apps.launch`, `apps.resume`, or `system.open`, persist state, and exit immediately when `handoff` starts with `exit_to_` or `session.handoff` arrives.
- Never add GPL or unlicensed upstream assets: keep all bundled assets strictly MIT, SIL OFL 1.1, or CC0 1.0, recorded in `ASSETS.md` and `THIRD_PARTY.md`.
- Always regenerate and visually inspect Store art via `./store/capture.sh` after UI changes.
