# Task 099 — Shrink the web bundle

## Goal and context

The web wasm is about 70 MB raw. GitHub warns above 50 MB per file and rejects above 100 MB, and the app will be served from GitHub Pages (which gzips). Reduce the size without changing native builds or behaviour. [Issue #99](https://github.com/AdamSmith-physics/QCDesigner/issues/99)

## Scope

- Add a `[profile.web-release]` (inherits `release`) in `Cargo.toml` tuned for size (for example `opt-level = "s"` or `"z"`, `lto`, `codegen-units = 1`, `panic = "abort"`, `strip`). Native `release` must not change.
- Make `scripts/build-web.sh` and `.github/workflows/web.yml` use it (the wasm output path becomes `target/wasm32-unknown-unknown/web-release/`). Run `wasm-opt -Oz` (binaryen) when available; in CI install a pinned binaryen release or skip with a clear message. Do not add unpinned third-party actions.
- Report raw and gzipped size for: current release, each profile tried, and with wasm-opt. Pick the best that still loads and runs. Prefer not to hurt runtime speed noticeably; say what you measured.
- Update `docs/web-build.md`.

## Acceptance criteria

- [ ] Raw wasm is reported before and after, with gzip sizes.
- [ ] `cargo +1.100.1 test --release --locked` (native) still passes and the native `release` profile is unchanged.
- [ ] The web bundle loads in the browser pane, renders the editor and has no console errors.
- [ ] CI web job builds with the new profile.

## Verification

Toolchains: native `cargo +1.100.1`; wasm `cargo +nightly-2026-10-31` with wasm-bindgen-cli 0.2.130 at `/private/tmp/claude-502/s/078334744665/scratchpad/wasm-tools/bin`. Always run cargo with `--locked` and `< /dev/null`. Serve the bundle with a static server and load it in the browser pane.

## Risks and implementation notes

`opt-level = "z"` can slow the renderer; compare `"s"`. Fat LTO over gpui may take a long CI time; report build time.
