# Task 108 — Export options dialog for bitmap formats

## Goal and context

PNG and JPEG export currently write with fixed settings (see `src/figure_export.rs`, `rasterize`). Add a pop-up so the user can choose the output before the file is saved. [Issue #108](https://github.com/AdamSmith-physics/QCDesigner/issues/108)

## Scope

- Choosing Export → PNG or JPEG opens a dialog (gpui-kit dialog, as used for other prompts) before the save sheet / web download. Options:
  - **Resolution**: scale presets (1×, 2×, 3×, 4×, 8×) and a DPI view (72/150/300/600), plus a live read-out of the resulting pixel size (width × height) and a warning/disable when it exceeds the existing raster size limit (see the `oversized_raster` test) instead of failing at save time.
  - **Background**: transparent (PNG only), white, or custom colour (hex input with a swatch). JPEG has no alpha: transparent is unavailable there and white is the default.
  - **Margin**: padding around the figure in figure units (default 0, with presets or a number field).
  - **JPEG quality** (1–100, default 90) if the encoder in use supports it; otherwise say so in the notes.
- Remember the last-used options for the rest of the session (struct in the root view state); persistence across launches is out of scope.
- PDF and SVG, plus text exports, keep their direct flow (SVG/PDF background options are out of scope but mention in notes whether a transparent-background SVG already works).
- Rendering takes the options through a new `RasterOptions` struct passed to `render_figure`/`save_figure`; defaults reproduce today's output byte-for-byte so goldens and existing tests stay valid.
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

- The JPEG default quality is 95, not 90, so that defaults stay byte-identical to the previous fixed export. The dialog opens at 95.
- The figure SVG has no background rectangle, so a transparent-background SVG already works. SVG and PDF background options remain out of scope.
- DPI only sets the pixel size: 1x is 72 dpi (one SVG pixel is one point, as in the PDF export), so 2x is 144 dpi. The encoders write no DPI metadata.
- JPEG quality is supported by the existing encoder (`JpegEncoder::new_with_quality`); no encoder change was needed.
- Options are remembered per format (PNG, JPEG) for the session only.
