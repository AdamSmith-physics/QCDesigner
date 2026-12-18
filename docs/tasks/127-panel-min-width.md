# Task 127 — Right-hand settings panel minimum width

## Goal and context

Issue #127. The right-hand panel in `src/views/root_view.rs` (the resizable panel holding the Gate Settings / Circuit Settings tab bar; sizes in `dimensions::root_view`, `BOTTOM_PANEL_MIN/SIZE/MAX`) can be dragged narrower than the two tab headers, which then clip. The user wants it never narrower than needed to show both headers clearly.

## Scope

- Raise the panel's minimum width so both tab headers ("Gate Settings", "Circuit Settings") are fully visible with comfortable padding, with the default size and maximum adjusted if needed (named constants in `dimensions.rs`, not magic numbers). Derive the minimum from the measured header text width plus tab padding where practical; otherwise measure once, add a margin, and document how it was derived. Check the rest of the panel's contents (inputs, the wire label grid, switches) also remain usable at the minimum.
- The other panels' minimums (canvas, palette) must keep working; the window's own minimum size should still be able to fit everything (check `main.rs` window options and raise the window minimum if the new panel minimum makes the canvas unusably small).

## Acceptance criteria

- [ ] Dragging the divider as far as it goes still shows both tab headers fully.
- [ ] No overlap or clipping of the panel contents at the minimum; the default layout is not noticeably changed.
- [ ] `cargo +1.100.1 test --release --locked` and the wasm check pass.

## Verification

Cargo with `--locked` and `< /dev/null`. Test any width-derivation function. Say plainly what you could not verify visually.

## Risks and implementation notes

Other tasks in flight: 128 (palette grouping, `gate_selector_view.rs`), 129 (copy/paste, circuit view/model/app.rs), 130 (fit-to-window, circuit view and the zoom controls). Keep edits to the panel size constants and layout code.
