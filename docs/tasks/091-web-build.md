# Task 091 — Bring the web (wasm) build into main

Issue: #91

## Goal and context

Spike #86 (branch `chore/086-web-spike`, findings in `docs/spikes/086-web-build.md` on that branch) showed the existing app runs in a browser from the same Rust code base (gpui 0.3.0 web platform, WebGPU, single-threaded wasm, no COOP/COEP headers). Promote that work into `main` as a supported build target, with desktop behaviour and tests unchanged. Browser file open/save/export is a separate follow-up task; here Export keeps the existing "not available on the web yet" error.

## Scope

Port the spike changes onto current `main` (do not merge or rebase the spike branch; port the code deliberately, using `git diff main...chore/086-web-spike` as reference):

- `Cargo.toml`/`Cargo.lock`: gpui-kit with `default-features = false` on wasm (native keeps `web-threads`), rust-embed `include-exclude`, wasm-only `wasm-bindgen` and `console_error_panic_hook`. Lock must change only by those edges.
- `src/main.rs`: window setup in a shared `launch(cx)`; `#[wasm_bindgen(start)]` entry for wasm. Keep the native minimum window size.
- `src/assets.rs`: web icon loading.
- `src/utils/latex_renderer.rs`: wasm-safe timestamp.
- `src/export_dialog.rs`: web stub for the save prompt.
- `scripts/build-web.sh`, `web/index.html`, `web/fonts/` (IBM Plex Sans, SIL OFL) and an entry for it in `THIRD_PARTY_FONTS.md`.
- A CI workflow `.github/workflows/web.yml` that builds the web bundle with the pinned nightly and wasm-bindgen-cli and uploads it as an artifact. It runs on pull requests and pushes to `main` that touch web-relevant paths, uses no secrets, and does not deploy anything.
- A short `docs/web-build.md` (how to build and serve locally, toolchain pins, known gaps). Do not copy the spike's `root_view.rs` change (already in main) or its spike docs/workflow.

Out of scope: file open/save/export in the browser, GitHub Pages deploy, size optimisation, Safari/Firefox testing.

## Acceptance criteria

- [x] `cargo +1.100.1 test --release --locked` passes with the same test count as `main`.
- [x] `cargo +1.100.1 build --release --locked` for native still works and desktop code paths are unchanged.
- [x] `scripts/build-web.sh <dir>` produces a bundle that loads in a browser and renders the editor.
- [x] The web CI job passes and uploads the bundle.
- [x] `Cargo.lock` diff contains only the intended dependency edges.

## Verification

- Native: `cargo +1.100.1 test --release --locked < /dev/null`.
- Web: follow `docs/web-build.md`; serve the output with `python3 -m http.server` and open it in a WebGPU-capable browser; place a gate.
- CI: all jobs green on the PR.

## Risks and implementation notes

- wasm needs `nightly-2026-10-31` and `wasm-bindgen-cli 0.2.130`; native uses Rust 1.100.1. Do not change the default pins used by `desktop.yml`.
- Keep every wasm-specific change behind `cfg(target_arch = "wasm32")` so desktop is unaffected.
- Always run cargo with `< /dev/null` and `--locked`.
