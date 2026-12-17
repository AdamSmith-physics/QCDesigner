# Task 107 — Zoomable, pannable canvas with many wires

## Goal and context

The editor caps circuits at 10 wires (`CircuitDocument::MAX_ROWS`) and 10,000 cells, has no zoom, and centres a narrow diagram in the viewport (so each auto-added column shifts it sideways, see task 106). Make large circuits comfortable to work with. [Issue #107](https://github.com/AdamSmith-physics/QCDesigner/issues/107)

This branch is stacked on `feature/106-auto-columns` (PR #111); rebase onto `main` once that merges.

## Scope

- **Zoom**: a small zoom control overlay on the canvas (zoom out, current percentage / reset to 100%, zoom in), plus shortcuts (platform modifier with `=`/`+`, `-`, `0`) handled in the canvas view (do NOT edit the native menu code in `src/app.rs`; menu items come later) and pinch / modifier-scroll zoom where GPUI exposes it. Range about 25%–400% with sensible steps. Zoom scales the whole circuit (cells, gates, wires, labels, text) uniformly and keeps hit-testing, selection, placement and the in-canvas inputs correct. Zoom is a view setting: not saved in the project, not undoable, does not affect any export (SVG/PNG/PDF/Quantikz/TikZ/QASM/Qiskit unchanged). Investigate first how the canvas is built (px constants in `src/utils/dimensions.rs`, `src/layout.rs`, `src/views/circuit_view.rs`) and choose the approach (a single zoom factor applied to layout dimensions and font sizes in the editor only) that does not disturb the shared layout used by SVG export; describe the choice in the PR notes.
- **Pan**: a "hand" (grabber) toggle in the same overlay; while active, dragging the canvas pans it. Also pan with Space+drag and middle-mouse drag, in addition to existing scrolling. Zooming around the cursor/centre should keep the point under it fixed where practical.
- **Anchoring**: stop centring a diagram that is narrower than the viewport; anchor it top-left so adding columns/wires does not shift existing content.
- **Many wires**: raise `MAX_ROWS` to 100 (and keep a cell cap sized so 100 wires × a few hundred columns is allowed, e.g. `MAX_CELLS` 50_000), check the Circuit Settings rows control, wire-label/wire-settings UI and the inspector still work, and measure that editing a 50-wire × 60-column circuit stays responsive on native (report frame/CPU observations; add virtualisation only if clearly needed). Check the web build too.
- Out of scope: menu items, minimap, fit-to-window (mention as a follow-up if easy).

## Acceptance criteria

- [ ] Zoom in/out/100% via buttons and shortcuts; the percentage is shown; placing, selecting and editing gates work at 50% and 200%.
- [ ] Hand tool, Space-drag and middle-drag pan the canvas; Space still types in text inputs.
- [ ] A narrow circuit is top-left anchored; adding columns does not move existing gates.
- [ ] Circuits up to 100 wires can be created; saved/loaded round-trips; exports of a 40-wire circuit work (test).
- [ ] Existing goldens and exports are unchanged. `cargo +1.100.1 test --release --locked` passes; `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown` passes.

## Verification

Run cargo with `--locked` and `< /dev/null`. Launch the native app and check zoom/pan/many wires (record the PID, stop only it); if the sandbox blocks seeing it, say so plainly. Load the web bundle in the browser pane if you can (serve with python http.server, stop by PID) and take screenshots at several zoom levels.

## Risks and implementation notes

Other tasks in flight edit `src/app.rs` (menus, 105) and the export handler (108); keep edits out of those. `root_view.rs` edits should be small. Uniform scaling must also scale pointer coordinates in the canvas hit-testing.

## Implementation notes

- Zoom is a view setting: `RenderSettings::scaled(zoom)` (editor only) scales gate size, label font, line thickness, corner radius and gaps; constants in `layout.rs` multiply by `settings.zoom()`. The editor then snaps gate size, row gap and column gap to whole device pixels (`snap_to_device_pixels`) because GPUI rounds element sizes to device pixels and would otherwise drift from the exactly placed wires at fractional zoom.
- Panning and zooming re-render the whole element tree (about 16 ms per frame for 50 wires x 60 columns in the test platform). Virtualising off-screen columns is a follow-up.
- Projects with more than `MAX_ROWS` wires are rejected on load; the file version is unchanged.

## Known limitations / follow-ups

- L2, L4, L6, L7 from the review were deliberately skipped (see the PR discussion).
- No gpui test compares rendered cell bounds with wire positions (the test platform has a 1.0 scale factor and debug selectors are off in release); only the snapping arithmetic is tested at scale factors 1.0 and 2.0.
- The classical-rail gap and swap erase margin do not scale with zoom.
- Cmd/Ctrl + `=`/`-`/`0`, Space-drag, middle-drag, modifier-scroll and pinch zoom were not verified running (the browser pane did not appear to deliver the shortcut keys; the native window could not be seen).
- First-click quirk: in the web bundle the first click after a zoom change sometimes only hovered and a second click worked. Not diagnosed; may be the test harness.
- Fit-to-window and a minimap are not implemented.
