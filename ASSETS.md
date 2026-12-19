# Assets Provenance & Licenses

Every asset shipped in `assets/` and `store/` is original to this repository or reused under an explicit permissive license (MIT, SIL OFL 1.1, or CC0 1.0). All upstream BananaLinux files are pinned to commit `4323ca9d7caeda0cf92d28e6c52359a2d1a19ada` of <https://github.com/Bananalinux/BananaLinux>.

## Bundled Runtime Assets (`assets/`)

| Path | Origin | Author / Upstream | License |
| --- | --- | --- | --- |
| `assets/chrome/banana-*.png` | BananaLinux `ui/assets/banana/` | JorreFog & Banana contributors | MIT (`licenses/BananaLinux-MIT.txt`) |
| `assets/chrome/wifi@1x.png`, `battery@1x.png` | BananaLinux / ROCKNIXDS `ui/assets/rnds/` | Banana contributors / ROCKNIXDS | MIT (`licenses/BananaLinux-MIT.txt`) |
| `assets/sounds/*.wav` (`scroll`, `select`, `back`, `fav`, `insert`, `notify`, `ready`) | BananaLinux / ROCKNIXDS `ui/assets/rnds/sounds/` | Banana contributors / ROCKNIXDS | MIT (`licenses/BananaLinux-MIT.txt`) |
| `assets/icons/*.png` (24 pixel UI & shelf icons) | BananaLinux `ui/assets/rnds/icons/` (`gen_icons.py` & mockup icons only) | Banana contributors / ROCKNIXDS | MIT (`licenses/BananaLinux-MIT.txt`) |
| `assets/platforms/*.png` (`nes`, `snes`, `gb`, `gbc`, `gba`, `psp`, `psx`, `n64`, `nds`, `arcade`, `megadrive`, `ports`, `pico-8`) | BananaLinux `themes/glass/icons/` from [Siddy212/canvas-es](https://github.com/Siddy212/canvas-es) | Siddy212 | CC0 1.0 |
| `assets/fonts/PixelifySans-Regular.ttf`, `PixelifySans-Medium.ttf` | BananaLinux `ui/assets/rnds/fonts/` (Google Fonts) | Stefie Justprince / Google Fonts | SIL OFL 1.1 (`licenses/PixelifySans-OFL-1.1.txt`) |
| `assets/fonts/fusion-pixel-12px-proportional-zh_hans.ttf` | [TakWolf/fusion-pixel-font](https://github.com/TakWolf/fusion-pixel-font) via BananaLinux | TakWolf (merges Ark Pixel, Cubic 11, Galmuri) | SIL OFL 1.1 (`licenses/fusion-pixel/`) |

## Store Listing Artwork (`store/`)

| Path | How it is produced | License |
| --- | --- | --- |
| `store/icon.png` (512×512) | Rendered by `banana-style-launcher --capture-store store` (`store/capture.sh`) using `assets/chrome/banana-48.png` and `PixelifySans-Medium.ttf` | MIT (with OFL font glyph raster) |
| `store/cover.png` (1920×1080) | Rendered by `banana-style-launcher --capture-store store` (`store/capture.sh`) compositing `assets/chrome/banana-48.png` and real screenshots | MIT (with OFL font glyph raster) |
| `store/screenshots/*.png` (6 × 1024×768) | Captured directly from the running engine via `store/capture.sh` | MIT |
