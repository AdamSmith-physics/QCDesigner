# Task 122 — Wire label selector as a wrapping grid

## Goal and context

Issue #122. PR 119 made the "Wire labels" selector in Circuit Settings (`src/views/circuit_settings_view.rs`) a compact connected `ButtonGroup` in a horizontally scrolling row. With a sideways-scroll mouse it also scrolls the panel, and without one the extra wires are hard to reach.

## Scope

Replace the scrolling strip with a wrapping grid of small, fixed-size, visually connected buttons (squares, about 26x22 px, label = wire index, small gap), several rows, no horizontal scrolling, wrapping to the panel width and growing vertically for up to 100 wires (the panel already scrolls vertically). Keep selection highlight, click behaviour and commit-on-switch logic unchanged. Keep digits legible up to 99. Look at how the result-wire/block-wire groups in `src/views/gate_settings_view.rs` are styled for consistency.

## Acceptance criteria

- [ ] No horizontal scrolling or scrollbar in the wire label selector; all wires reachable by wrapping rows.
- [ ] Buttons are small and uniform; selected wire clearly highlighted; clicks switch wires as before.
- [ ] `cargo +1.100.1 test --release --locked` and the wasm check pass.

## Verification

Cargo with `--locked` and `< /dev/null`. Say plainly what you could not verify visually.
