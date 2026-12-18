# Web build

QCDesigner also builds for the browser (`wasm32-unknown-unknown`) from the same code base, using gpui's web platform on WebGPU. It is single-threaded, so no COOP/COEP headers are needed.

## Toolchain pins

- Rust `nightly-2026-10-31` with the `wasm32-unknown-unknown` target (stable does not yet build `gpui-macros`).
- `wasm-bindgen-cli 0.2.130`, matching `wasm-bindgen` in `Cargo.lock`.
- Optional: `wasm-opt` from binaryen (CI pins `version_133`). `scripts/build-web.sh` runs `wasm-opt -Oz` when it is on PATH and prints a notice when it is not.
- Native builds keep using Rust 1.100.1; the pins above do not change the default toolchain.

```sh
rustup toolchain install nightly-2026-10-31 --profile minimal --target wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
```

## Build and serve

```sh
scripts/build-web.sh target/web
cd target/web && python3 -m http.server 8000
```

Open http://localhost:8000 in a recent Chrome or Edge (WebGPU is required). The script writes `index.html`, `pkg/` (wasm and JS glue) and `assets/icons/` (icons are fetched at runtime). The first load downloads tens of MB (about 16 MB gzipped, which GitHub Pages serves).

## Bundle size

The script builds with `[profile.web-release]` in `Cargo.toml` (inherits `release`; `opt-level = "s"`, fat LTO, `codegen-units = 1`, `panic = "abort"`, `strip`). Native `release` is unchanged. The wasm lands in `target/wasm32-unknown-unknown/web-release/`. Sizes of the `wasm-bindgen` output (`QCDesigner_bg.wasm`):

| Build | Raw | gzip -9 |
| --- | --- | --- |
| `release` (before) | 72.8 MB | 22.9 MB |
| `web-release`, `opt-level = "s"` | 41.5 MB | 15.9 MB |
| `s` + `wasm-opt -Oz` (chosen) | 38.6 MB | 16.0 MB |
| `z` | 36.4 MB | 14.3 MB |
| `z` + `wasm-opt -Oz` | 34.2 MB | 14.4 MB |

`s` was chosen over `z` to avoid slowing the renderer for a 1.6 MB gzip saving; runtime speed was not benchmarked. Build time on a 16-core Mac: about 2m50s for `release`, 3m56s for `s`.

## CI

`.github/workflows/web.yml` builds the bundle on pull requests and pushes to `main` that touch web-relevant paths, and uploads it as the `QCDesigner-web` artifact. It uses no secrets and deploys nothing.

## Known gaps

- Files: Open uses a file picker and Save and every Export download a file (there is no persistent path, so Save always downloads, named after the circuit name, or after the opened file while the circuit is unnamed). The File System Access API, drag and drop and unsaved-change prompts on closing the tab are not implemented. PNG, JPEG and PDF export use only the bundled fonts on the web (no system fonts), so text in fonts that are not bundled falls back to the bundled sans.
- Save marks the circuit as saved as soon as the download starts, so if you cancel the browser's own save prompt the editor still treats the work as saved (and Open will not warn about discarding changes).
- Open relies on the browser's `cancel` event on the file input. In a browser without it, cancelling the dialog leaves Open, Save and Export disabled until the page is reloaded.
- Some browsers may append `.json` or `.txt` to downloaded `.qcd`, `.tex` or `.qasm` files; only Chrome has been tried.
- The bundle is still large (about 39 MB raw, 16 MB gzipped). Further shrinking would need code splitting or dropping dependencies such as `typst-render`.
- Only Chrome with WebGPU has been tried. Firefox, Safari, touch, high-DPI and clipboard are untested.
- `web/fonts/IBMPlexSans-Regular.ttf` is a placeholder for the system UI font that the web platform expects.
- LaTeX labels use a fixed epoch date on the web because the system clock is unavailable.
