# Banana Style Launcher

A crisp, pixel-art custom home screen for **Gizlet OS (v0.19.0+)**, styled after [BananaOS (BananaLinux)](https://bananaos-cfw.dev) and built as a comprehensive, real-world example of a `launcher`-type Gizlet.

## Highlights

- **Authentic BananaOS Pixel Aesthetic** — 4×4 pixel dot-grid backdrop, dark and warm-cream light themes, 7 Banana accent palettes (Yellow, Orange, Blue, Red, Green, Purple, Pink), speech-bubble title headers, tactile keycap bars, and the iconic raised focus sleeve.
- **Adaptive Layout & 60 FPS Tuning** — Scales cleanly across R36S (`640×480`), square (`720×720`), R36MAX2 (`1024×768`), widescreen (`1280×720`, 7-slot dock), and portrait screens with rotating Mali-G31 / Panfrost render batches, single-pass in-memory font atlas building, and baked QR & dot-grid textures.
- **Interactive Setup Guide** — Opening the app directly from **Apps** before granting permissions opens an interactive Setup Guide & live theme/accent preview (changes save automatically for your home screen), rather than exiting abruptly.
- **Smart Shelves & Fast Search** — Favorites, Recently Played, Games, Apps, dynamic installed Platform shelves (Ports, NES, SNES, GB/GBC, GBA, PSP, PSX, N64, and more), Services, live Gizlet Store Picks, Device Tools, and an A–Z instant filter with left analog stick & held-direction repeat support.
- **Complete Gizlet OS Host Proxy Integration** — Uses all 8 Gizlet OS custom-launcher permissions gracefully (auto-granted basics plus opt-in power tools, Preview mode, and Kids Mode support):
  - **Quick Menu (`START`)**: live system volume & mute, screen brightness, theme/accent/language/sound switches, profile switching, sleep, power menu, and one-tap return to System Home.
  - **Device Tools Hub**: BananaOS-style 6-card hub with **External Files** (TF2/USB browsing & local `.gzl` installs), **Save Vault** (zip backup to `/home`, restore & clear), **Storage & Apps** (disk breakdown & uninstall), **Downloads Queue**, **Now Playing** media controls, and a 6-card **System Settings** launcher.
  - **App Options (`X`)**: launch or resume background apps, toggle favorites, open system app details or Store updates, back up or clear saves, and uninstall.
- **Background Audio Etiquette** — Ships BananaOS's MIT pixel UI sound effects and lowers volume automatically whenever another app plays audio in the background.

## Setting as Your Home Screen

1. Install **Banana Style Launcher** from the Gizlet Store (requires Gizlet OS v0.19.0+).
2. Highlight it in the built-in Launcher, press **Y** for Details, and select **Set as home launcher** (or try it read-only first with **Try it**).
3. Optional power tools (**External Files**, **Save Vault**, **Storage & Apps**) stay off by default until you enable their permissions in **Launcher permissions**.
4. Hold **SELECT** for 1 second while starting, or choose **FN → Quit** / **START → Return to System Home** anytime to go back to the built-in Launcher.

## Credits & Open-Source Attribution

Designed as a respectful tribute and reference implementation inspired by **BananaOS (BananaLinux)**:

- Website: <https://bananaos-cfw.dev>
- Source: <https://github.com/Bananalinux/BananaLinux>

Curated assets are reused under their original open licenses: BananaLinux & ROCKNIXDS pixel chrome, icons, palette, and sound effects (MIT), **Pixelify Sans** and **Fusion Pixel Font 12px** (SIL OFL 1.1), and **Canvas** console icons by Siddy212 (CC0 1.0). See the in-app **About BananaOS** screen (`START → About BananaOS & Credits`) for full notices and scannable QR links.
