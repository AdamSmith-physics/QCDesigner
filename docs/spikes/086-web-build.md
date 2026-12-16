# Spike 086: run QCDesigner in a browser (gpui 0.3.0, single code base)

Date: 2026-12-16. Branch `chore/086-web-spike`, stacked on `chore/082-gpui-1-0`. Not for merge.

## Verdict

The existing app runs in a browser from the same code base. It renders on WebGPU, takes mouse and keyboard
input, and places gates, undoes, toggles LaTeX labels (Typst runs in the browser) and switches theme. File
saving is not implemented, so Export shows an error notification. Total change: about 100 lines plus a Cargo
feature change, all cfg-gated, desktop behaviour unchanged (281 tests pass with `cargo +1.100.1 test --release --locked`).

## What I did

- Toolchain `nightly-2026-10-31` (story-web's pin) with `wasm32-unknown-unknown`, `wasm-bindgen-cli 0.2.130`
  (matches the lock), both installed without changing the default toolchain. Build: `scripts/build-web.sh <outdir>`.
- `Cargo.toml`: `gpui-kit` with `default-features = false` and the feature list minus `web-threads` on wasm (native
  still gets `web-threads`), `rust-embed` `include-exclude`, wasm-only `wasm-bindgen` and `console_error_panic_hook`.
  `Cargo.lock` gains only those two dependency edges (both crates were already locked).
- Single-threaded wasm: no `SharedArrayBuffer`, so no COOP/COEP headers are needed. The page worked from plain
  `python3 -m http.server`, which sends none.
- `src/main.rs`: the window setup moved into `launch(cx)`, shared by native `main` and a `#[wasm_bindgen(start)]`
  entry that builds the web platform the way `story-web` does. The bin target is enough; no separate lib/cdylib.
- `src/assets.rs`: `CompositeAssets` takes the icon endpoint on web (icons are fetched from `./assets/icons/*.svg`,
  copied by the build script from gpui-kit-assets). The web loader answers `None` until an icon has arrived, which
  previously surfaced as "asset not found" errors.
- Web needs the family IBM Plex Sans registered (the web platform maps `.SystemUIFont` to it) or the first
  measurement panics. I copied `IBMPlexSans-Regular.ttf` (49 KB, SIL OFL, plus OFL.txt) from the public
  gpui-component repo into `web/fonts/`. A proper fix is to bundle our own font under that name or find a config
  hook; `THIRD_PARTY_FONTS.md` would need an entry.
- `src/utils/latex_renderer.rs`: `OffsetDateTime::now_utc()` panics on wasm; pinned to the epoch there.
- `src/export_dialog.rs`: on wasm the save prompt returns "saving files is not available on the web yet".

## Verified in the Browser pane (WebGPU adapter available, backend BrowserWebGpu)

Rendered: title bar, canvas with wires and grid, palette, settings panels, tabs, Export menu.
Worked: select cell, place H and CNOT, selection and settings panel, LaTeX toggle (typeset italic H),
typing in the label field via key presses (the harness `type` action did not insert text, key presses did; I
believe that is the tool, not the app, but did not confirm in a normal browser), Ctrl+Z undo (removed edit, then
the gate), dark theme toggle, Export menu, error notification on export, icons after a reload fix.
No panics in the final build.

Not verified: WebGL fallback, Safari/Firefox, touch, window resize behaviour, high-DPI, clipboard, IME,
the `wasm-opt` output running in the browser, Export PNG/PDF (they would hit the same stub first).

## Size

- `cargo build --release` wasm, after wasm-bindgen: 69,979,582 bytes raw (66.7 MiB); gzip -9 22.3 MB; brotli 13.2 MB.
- After `wasm-opt -Oz`: 49,887,470 raw; gzip 20.4 MB; brotli 13.0 MB. Not run in a browser.
- Icons: 7.1 MB for all 1,830 SVGs, fetched on demand (could ship only the ones used).
- No LTO, `opt-level` 3, no strip. Bundled app fonts are 4.7 MB; typst, resvg and gpui make up the rest. I did not profile with twiggy.
- First load is slow (tens of MB); I did not measure load time.

## Remaining work for a GitHub Pages deploy (ordered)

1. Decide on download/upload: Export (SVG/PNG/JPEG/PDF/LaTeX) via Blob + anchor download, and open/save of `.qcd`
   via `<input type=file>`. Drop `tempfile` atomic-write code paths on web. Menus (Open/Save) are not visible on web
   and have no shortcuts, so they need toolbar buttons.
2. Fonts: bundle a proper system-font replacement; replace `fontdb.load_system_fonts()` in `figure_export.rs`
   with the bundled fonts for PNG/PDF export (not exercised here).
3. Size: release profile (`lto`, `opt-level = "z"` or "s", `codegen-units = 1`, `strip`), `wasm-opt -Oz`, check what
   Pages compresses (I believe Pages serves gzip rather than brotli, which would mean about 20 MB; not checked), lazy-load or drop fonts/icons.
4. Loading page: progress indicator, `WebAssembly.instantiateStreaming`, canvas sizing/CSS, favicon, title.
5. CI: a workflow building with the pinned nightly and wasm-bindgen-cli, publishing `target/web` to Pages
   (project pages sit under `/QCDesigner/`; the icon base URL already derives from the page URL).
6. Browser coverage: Safari and Firefox WebGPU/WebGL fallback, resize, high-DPI, copy/paste, keyboard shortcuts (Cmd vs Ctrl).
7. Keep two toolchains in mind: wasm needs the nightly pin; native uses 1.100.1. Retire the pin once stable gets
   `trim_prefix_suffix` (stable 1.96 failed in `gpui-macros 0.3.0`).
