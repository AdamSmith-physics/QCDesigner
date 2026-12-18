# Task 108 — Export options dialog for bitmap formats

## Goal and context

PNG and JPEG export currently write with fixed settings (see `src/figure_export.rs`, `rasterize`). Add a pop-up so the user can choose the output before the file is saved. [Issue #108](https://github.com/AdamSmith-physics/QCDesigner/issues/108)

## Scope

- Choosing Export → PNG or JPEG opens a dialog (gpui-kit dialog, as used for other prompts) before the save sheet / web download. Options:
  - **Resolution**: scale presets (1×, 2×, 3×, 4×, 8×) and a DPI view (72/150/300/600), plus a live read-out of the resulting pixel size (width × height) and a warning/disable when it exceeds the existing raster size limit (see the `oversized_raster` test) instead of failing at save time.
  - **Background**: transparent (PNG only), white, or custom colour (hex input with a swatch). JPEG has no alpha: transparent is unavailable there and white is the default.
  - **Margin**: the only space around the figure, in figure units (default 10, presets 0/5/10/20 or a number field). 0 is a tight crop of the figure's ink bounding box: the SVG's built-in padding (`EXPORT_MARGIN`) is cropped from raster exports.
  - **JPEG quality** (1–100, default 90) if the encoder in use supports it; otherwise say so in the notes.
- Remember the last-used options for the rest of the session (struct in the root view state); persistence across launches is out of scope.
- PDF and SVG, plus text exports, keep their direct flow (SVG/PDF background options are out of scope but mention in notes whether a transparent-background SVG already works).
- Rendering takes the options through a new `RasterOptions` struct passed to `render_figure`/`save_figure`; the default margin of 10 replaces the old fixed 8-unit padding, so default raster exports are slightly larger than before (scale, background and quality defaults are unchanged).
- Works on native and web (web path downloads after the dialog).
- Cancel aborts with no side effects. Escape cancels; Enter confirms.

## Acceptance criteria

- [x] PNG export offers transparent / white / custom backgrounds; a transparent PNG has alpha 0 outside the ink (test with a decoded pixel).
- [x] 2× scale gives exactly twice the pixel dimensions (test); margin adds the expected pixels (test); JPEG respects quality (larger file at higher quality for a nontrivial figure) if supported.
- [x] Over-limit sizes are prevented in the dialog with a clear message.
- [x] Defaults give the same bytes as before (existing tests unchanged).
- [x] `cargo +1.100.1 test --release --locked` passes; `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown` passes.

## Verification

Run cargo with `--locked` and `< /dev/null`. Run the native app (record PID, stop only it) and drive the dialog; report what you could not check. If you can, load the web bundle in the browser pane too (serve with python http.server, stop it by PID).

## Risks and implementation notes

Other tasks in flight edit `src/app.rs` (menus) and the circuit model/canvas; keep `root_view.rs` edits to the export handler and a new dialog module. JPEG quality may need a different encoder than the current one.

## Implementation notes

- The JPEG default quality is 95, not 90, to match the previous fixed export. The dialog opens at 95.
- Raster margin replaces, rather than adds to, the SVG's built-in 8-unit padding, which `figure_export` crops using `svg_export::EXPORT_MARGIN`. The dialog's pixel read-out uses the same `RasterOptions::pixel_size` as the rasterizer (test-checked against decoded output).
- Escape: the app bound Escape to `ExitFullscreen` with no key context. GPUI ranks a context-free binding as deep as the focused element, and this one was registered last, so it outranked every other Escape binding; its global handler then stopped the key even when not in full screen. Escape never reached text fields, dialogs or menus. The tests did not register the app's global handlers, so the unhandled action passed on and they passed. Now `ExitFullscreen` is bound in the `Editor` context and handled by `RootView`, which leaves full screen or passes the key on. The dialog's own Escape (`Cancel`) then closes it from any field, so the dialog needs no binding of its own. The dialog tests now set up with `app::init`; they fail without the fix. Checked in the real macOS app by posting native key events through `NSApp sendEvent:` (temporary tracing, removed): typing then Escape closes the dialog, and Escape in the editor still leaves full screen.
- The figure SVG has no background rectangle, so a transparent-background SVG already works. SVG and PDF background options remain out of scope.
- DPI only sets the pixel size: 1x is 72 dpi (one SVG pixel is one point, as in the PDF export), so 2x is 144 dpi. The encoders write no DPI metadata.
- JPEG quality is supported by the existing encoder (`JpegEncoder::new_with_quality`); no encoder change was needed.
- Options are remembered per format (PNG, JPEG) for the session only.
