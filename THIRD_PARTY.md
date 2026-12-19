# Third-Party Notices & Credits

This project is an official Gizlet OS custom home-screen launcher example inspired by **BananaOS (BananaLinux)** (<https://bananaos-cfw.dev>, <https://github.com/Bananalinux/BananaLinux>).

All original Rust code in `src/` and scripts in `scripts/` are licensed under the MIT License (see [LICENSE](LICENSE)).

The pixel-art visual design language (dark and light palettes, accent shades, and layout motifs) and the curated assets below are reused from BananaLinux at commit `4323ca9d7caeda0cf92d28e6c52359a2d1a19ada` in full compliance with their respective licenses:

| Asset / Component | Path | Upstream Source | License |
| --- | --- | --- | --- |
| BananaOS brand sprites, pixel palette constants & UI design inspiration | `assets/chrome/banana-*.png`, `src/theme.rs` | [Bananalinux/BananaLinux](https://github.com/Bananalinux/BananaLinux) (`ui/assets/banana/`, `ui/rnds/RndsUI.cpp`) | MIT (`licenses/BananaLinux-MIT.txt`) |
| ROCKNIXDS Pixel UI chrome sprites, UI sound effects & `gen_icons.py` pixel icons | `assets/chrome/{wifi,battery}@1x.png`, `assets/sounds/*.wav`, `assets/icons/*.png` | [Bananalinux/BananaLinux](https://github.com/Bananalinux/BananaLinux) / [Bananalinux/ROCKNIXDS](https://github.com/Bananalinux/ROCKNIXDS) (`ui/assets/rnds/`) | MIT (`licenses/BananaLinux-MIT.txt`) |
| Pixelify Sans (Regular & Medium, with BananaLinux Cyrillic glyph mapping) | `assets/fonts/PixelifySans-*.ttf` | [Bananalinux/BananaLinux](https://github.com/Bananalinux/BananaLinux) / Google Fonts | SIL OFL 1.1 (`licenses/PixelifySans-OFL-1.1.txt`) |
| Fusion Pixel Font 12px Proportional (Simplified Chinese / CJK) | `assets/fonts/fusion-pixel-12px-proportional-zh_hans.ttf` | [TakWolf/fusion-pixel-font](https://github.com/TakWolf/fusion-pixel-font) (merges Ark Pixel Font, Cubic 11, Galmuri) | SIL OFL 1.1 (`licenses/fusion-pixel/`) |
| Console / Platform icons (`nes`, `snes`, `gb`, `gbc`, `gba`, `psp`, `psx`, `n64`, `nds`, `arcade`, `megadrive`, `ports`, `pico-8`) | `assets/platforms/*.png` | [Siddy212/canvas-es](https://github.com/Siddy212/canvas-es) via BananaLinux `themes/glass/icons/` | CC0 1.0 |

## Intentionally Excluded Upstream Assets

To keep this repository cleanly MIT + SIL OFL 1.1 + CC0 1.0, assets under GPL or without an explicit open redistribution license (such as `retroarch.png` and BenJelter's console icon pack) are **not** included.
