# App icon

The artwork is `assets/icon/source.png` (supplied by the owner, 1254x1254 RGBA, an opaque rounded tile roughly x 26-1225, y 34-1230, slightly off-centre, with a soft bevel and no margin). `scripts/make-icons.py` (Python 3 + Pillow, plus `iconutil` on macOS) builds every icon from it. The outputs are committed; the script is deterministic and is not run in CI. The artwork is never recoloured, re-masked or stretched: the script crops the tile from its alpha channel, scales it uniformly and centres it.

## Guideline research and conclusions

- Apple's Human Interface Guidelines say macOS app icons are square art that the system masks to a rounded shape, and Apple's downloadable template includes the system drop shadow. Source: [HIG, App icons](https://developer.apple.com/design/human-interface-guidelines/app-icons.md).
- The numbers (1024x1024 canvas, 824x824 rounded square centred, corner radius about 185.4) come from an Apple developer forum answer, not from the HIG text, so they are a community-verified approximation of Apple's template. Source: [Specs for app icon for macOS app](https://developer.apple.com/forums/thread/670578).
- A `.icns` is built from an `.iconset` with 16, 32, 128, 256, 512 at 1x and 2x (32, 64, 256, 512, 1024 pixels respectively), converted with `iconutil`. (Standard tooling; checked locally by converting the `.icns` back and measuring every size with `sips`.)
- macOS 26 (Tahoe): the system forces icons into its own squircle and applies a lighting effect; the layered "Liquid Glass" look needs an `.icon` file from Icon Composer compiled into an asset catalog, and developers report that macOS prefers the asset-catalog icon over a legacy `.icns`. Sources: [Icon Composer: any way to add icons for older macOS versions?](https://developer.apple.com/forums/thread/794485), [Icons in macOS 26 (heise)](https://heise.de/-11075561). Reports are mixed and partly beta-era; not verified on a Tahoe machine here.

Decisions:

- **macOS master** (`assets/icon/QCDesigner-macos-1024.png`): tile scaled to 824 px (longest side; the tile is 1199x1197, so 824x823), centred, on a 1024 transparent canvas, with a shadow of Gaussian blur 28 (sigma 14), 12 px downward offset, black at 40 %. Apple's template shadow is subtle; 40 % at this blur is on the stronger side of the 30-50 % range so the pale tile separates from light Finder windows. Re-tune `SHADOW_ALPHA` in the script if it looks heavy.
- Smaller iconset sizes are downscaled from the master with Lanczos; sizes of 64 px and below get a light unsharp mask (radius 0.6, 60 %).
- **Windows** (`QCDesigner.ico`, frames 16, 24, 32, 48, 64, 128, 256, PNG-compressed): tight crop, no shadow, so the tile fills the frame.
- **Linux** (`assets/icon/linux/hicolor/<n>x<n>/apps/QCDesigner.png`, n = 16 to 512, 4 % transparent margin) and `QCDesigner.desktop`.
- **Web**: `favicon.ico` (16, 32, 48), `icon-192.png`, `icon-512.png` (tight crop, transparent corners), `apple-touch-icon.png` (180 px, opaque, full-bleed: the tile cropped 7 % inside on each side to remove corners and bevel, because iOS applies its own mask), and `manifest.webmanifest`.

## Limitations

- This is a flat, legacy-style icon. A native Liquid Glass appearance on macOS 26 needs layered artwork (separate background and foreground layers) authored in Icon Composer by the designer. Until then macOS 26 will show the flat tile, possibly inside its own mask or with its default lighting.
- The source has slightly ragged edge pixels along the tile border (small light specks near the corners at full size); they are invisible at normal sizes. A cleaner-edged source would improve the 1024 master.
- Small sizes: at 32 px the pencil, its yellow body and the tile read well, but the H box and CNOT symbol are blurry grey marks. At 16 px only the diagonal yellow pencil on a pale tile remains. A simplified small-size variant (pencil only, thicker lines, no circuit) would be better for 16 and 32 px; this is for the designer.
- The 64 px frame in the `.iconset` (`icon_32x32@2x.png`) is part of the standard set.

## Wiring

- macOS: `[package.metadata.bundle] icon` in `Cargo.toml`; `cargo bundle` copies `QCDesigner.icns` to `Contents/Resources` and sets `CFBundleIconFile` to `QCDesigner.icns` (verified). `.gitignore` has an exception because `*.icns` is otherwise ignored.
- Windows: `build.rs` embeds `assets/icon/QCDesigner.ico` through `assets/icon/windows.rc` using `embed-resource` (a Windows-only build-dependency; the crate was already in `Cargo.lock` through GPUI). Not built or run on Windows here.
- Linux: `scripts/package-linux.sh` ships the hicolor PNGs and the `.desktop` file. At runtime GPUI 0.3.0 can set a window icon on X11 only (`WindowOptions.icon`); `src/main.rs` sets it plus the app id `QCDesigner` on Linux/FreeBSD. Wayland and desktop environments rely on the installed `.desktop` file and icons.
- Web: `web/index.html` links the favicon, apple-touch-icon and manifest; `scripts/build-web.sh` copies them into the output.
