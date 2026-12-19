#!/usr/bin/env bash
# Regenerates all Gizlet Store artwork (512x512 icon, 1920x1080 cover, and
# six 1024x768 screenshots) directly with Banana Style Launcher's own engine.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked --release
./target/release/banana-style-launcher --capture-store store
ls -lh store/icon.png store/cover.png store/screenshots/
