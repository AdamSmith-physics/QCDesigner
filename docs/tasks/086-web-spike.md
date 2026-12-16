# Task 086 — Spike: run the app in a browser

Issue: #86. Branch `chore/086-web-spike` is stacked on `chore/082-gpui-1-0` (PR #83, not merged). Findings: `docs/spikes/086-web-build.md`. Not for merge; `docs/spikes/081-wasm-feasibility.md` lives on `chore/081-wasm-spike` (read it with `git show chore/081-wasm-spike:docs/spikes/081-wasm-feasibility.md`).

## Goal

Find out how far the app is from running in a browser on gpui 0.3.0 and its web platform (`gpui_platform_web`), with the aim of a single code base. Compare with `crates/story-web` in a shallow clone of the public gpui-component repository (see 081 notes; clone under the scratchpad, never inside the repo).

## Scope

- Add a wasm entry (cdylib/`wasm_bindgen(start)` or whatever story-web does), cfg-gated so the desktop build is unchanged. Keep desktop `cargo test --release --locked` green (281 tests).
- Use the nightly pinned by story-web's `rust-toolchain.toml` (install with `rustup toolchain install <pin> --profile minimal --target wasm32-unknown-unknown`, never changing the default toolchain). Install `wasm-bindgen-cli` (version matching the lock) with `cargo install --root <scratchpad>/wasm-tools`.
- Port only what is needed to get a window rendering: the icon assets fix from the 081 spike, rust-embed `include-exclude`, replace native-only calls on wasm (save/open dialogs may be stubbed with a visible "not available on web yet" message; system fonts gated to bundled fonts; `Instant`/`SystemTime`).
- Serve the output with a local static server (`python3 -m http.server`, started by PID and stopped by PID) and drive it with the built-in browser tools if WebGPU/WebGL works there; record what renders, what is interactive (adding a gate, selecting, undo), console errors, and wasm size raw/gzipped (after `wasm-opt -Oz` if available).

## Acceptance criteria

- [ ] Native build and tests unaffected.
- [ ] The findings doc states plainly: does the editor render, does input work, what is broken, the size, and an ordered list of the remaining work for a Pages deploy.
- [ ] Any experimental code is committed on the branch; nothing is pushed or merged.

## Risks

- Browser pane may lack WebGPU; say so and record what fallback was tried. Time-box to roughly 2 hours of work and stop with a report if stuck.
