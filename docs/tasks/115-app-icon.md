# Task 115 — Prepare the app icon

## Goal and context

The owner supplied artwork at `assets/icon/source.png` (1254×1254 RGBA: a pencil drawing a circuit on a rounded-square tile). The opaque tile spans roughly x 26–1225, y 34–1230 (slightly off-centre, no margin, no shadow; the corners are transparent, with a soft bevel edge). Prepare it properly for macOS first, then Windows, Linux and the web, following Apple's guidelines. [Issue #115](https://github.com/AdamSmith-physics/QCDesigner/issues/115)

## Scope

1. **Research current guidance first** with generic web searches (do not mention this project): the macOS app icon template (1024×1024 canvas, the rounded-square shape about 824×824 centred with transparent margin and a soft drop shadow, corner radius/continuous curve), required `.iconset`/`.icns` sizes (16, 32, 128, 256, 512 at 1x and 2x), the Human Interface Guidelines for app icons, and what macOS 26 (Tahoe, Icon Composer / Liquid Glass) does with a flat legacy `.icns`. Record the conclusions and sources in `docs/app-icon.md`, including the honest limitation that a native Liquid Glass look needs layered artwork made in Icon Composer by the designer.
2. **A reproducible generator** `scripts/make-icons.py` (Python 3 + Pillow, documented; commit its outputs, do not run it in CI) that builds from `assets/icon/source.png`:
   - Detect the tile's bounding box from the alpha channel, crop, and centre it (the artwork is off-centre) — do not stretch, re-mask or recolour the artwork.
   - **macOS master** 1024×1024: tile scaled to 824 px, centred, with the standard shadow (about 28 px blur, ~12 px y-offset, black ~30–50 % — pick and justify), transparent elsewhere. From it build `assets/icon/QCDesigner.iconset` sizes and `QCDesigner.icns` (use `iconutil`, available on macOS). Downscale with a high-quality filter and sharpen lightly for ≤64 px.
   - **Windows** `QCDesigner.ico` with 16, 24, 32, 48, 64, 128, 256 px frames, using the tight-cropped tile (no big margin, no shadow).
   - **Linux** hicolor PNGs 16–512 (tight crop with a small margin) plus a `QCDesigner.desktop` file.
   - **Web**: `web/favicon.ico` (16/32/48), `web/icon-192.png`, `web/icon-512.png`, `web/apple-touch-icon.png` (180 px; iOS masks it, so it must be opaque and full-bleed: crop inside the tile far enough to remove the transparent corners and bevel, say about 7 % each side, and scale), and a `web/manifest.webmanifest`.
3. **Inspect the results** at 1024, 128, 32 and 16 px on light and dark backgrounds (save contact sheets under the scratchpad and describe what you see). The pencil detail will be fine at large sizes; report honestly how legible the 16/32 px versions are. Do not redraw the artwork; if small sizes are poor, say so and suggest a simplified small-size variant for the designer.
4. **Wire it in:**
   - macOS: `[package.metadata.bundle] icon = [...]` in `Cargo.toml` for cargo-bundle 0.10.0 (check the accepted format; verify what lands in `Contents/Resources` and `CFBundleIconFile` in Info.plist; if cargo-bundle is installed, run `scripts/package-macos.sh` or `cargo bundle` and inspect, otherwise read its source/docs and say it is unverified).
   - Windows: embed the `.ico` in the executable. Prefer a `build.rs` that only does anything for `target_os = "windows"` (e.g. with the `winresource` build-dependency; check licence and that `Cargo.lock` updates cleanly with `--locked` semantics: update the lockfile deliberately). Native macOS/Linux/wasm builds must not be affected.
   - Linux: `scripts/package-linux.sh` includes the icon PNGs and `.desktop` file in the tar.gz.
   - Web: `web/index.html` gets `<link rel="icon">`, apple-touch-icon and manifest links; `scripts/build-web.sh` copies the files into the output.
   - Window/taskbar icon at runtime where GPUI supports setting one (native Windows/Linux); report if GPUI offers no API.
5. Add a note in `THIRD_PARTY_FONTS.md` or README only if the artwork needs a credit (it does not; it is the owner's).
Out of scope: redrawing the icon, Icon Composer layered artwork, code signing.

## Acceptance criteria

- [ ] `QCDesigner.icns` opens with `iconutil`/`sips` checks (all sizes present and correctly sized), and the 1024 master is a centred 824 px tile on transparent background with a soft shadow.
- [ ] `.ico` contains the listed frames; PNG sets and web files exist and are referenced.
- [ ] `docs/app-icon.md` records the guideline research with sources and the limitations.
- [ ] Native tests still pass: `cargo +1.100.1 test --release --locked`; wasm check `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown` passes; `bash scripts/build-web.sh` output contains the icons (optional if slow; at least inspect the script).
- [ ] Generated files are committed; the script is deterministic (re-running yields identical files).

## Verification

Run cargo with `--locked` and `< /dev/null`. Use the scratchpad for contact sheets and temp files. If you build a web bundle or launch the app, record the PID and stop only that.

## Risks and implementation notes

Other branches in flight touch `Cargo.toml` (a profile section), `scripts/build-web.sh` and `web/index.html`; keep edits small and localised so merges are trivial.
