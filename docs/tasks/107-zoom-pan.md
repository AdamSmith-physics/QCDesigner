# Task 107 — Zoomable, pannable canvas with many wires

## Goal and context

The editor caps circuits at 10 wires (`CircuitDocument::MAX_ROWS`) and 10,000 cells, has no zoom, and centres a narrow diagram in the viewport (so each auto-added column shifts it sideways, see task 106). Make large circuits comfortable to work with. [Issue #107](https://github.com/AdamSmith-physics/QCDesigner/issues/107)

This branch is stacked on `feature/106-auto-columns` (PR #111); rebase onto `main` once that merges.

## Scope

- **Zoom**: zoom controls at the right end of the Gate Palette tab strip under the canvas (hand tool, zoom out, current percentage / reset to 100%, zoom in), plus shortcuts (platform modifier with `=`/`+`, `-`, `0`) handled in the canvas view (do NOT edit the native menu code in `src/app.rs`; menu items come later) and pinch / modifier-scroll zoom where GPUI exposes it. Range about 25%–400% with sensible steps. Zoom scales the whole circuit (cells, gates, wires, labels, text) uniformly and keeps hit-testing, selection, placement and the in-canvas inputs correct. Zoom is a view setting: not saved in the project, not undoable, does not affect any export (SVG/PNG/PDF/Quantikz/TikZ/QASM/Qiskit unchanged). Investigate first how the canvas is built (px constants in `src/utils/dimensions.rs`, `src/layout.rs`, `src/views/circuit_view.rs`) and choose the approach (a single zoom factor applied to layout dimensions and font sizes in the editor only) that does not disturb the shared layout used by SVG export; describe the choice in the PR notes.
- **Pan**: a "hand" (grabber) toggle in the same controls; while active, dragging the canvas pans it. Also pan with Space+drag and middle-mouse drag, in addition to existing scrolling. Zooming around the cursor/centre should keep the point under it fixed where practical.
- **Anchoring**: a circuit smaller than the viewport is centred in that axis (as before this task); a larger one is anchored top-left and scrolls. The centring margin falls continuously to zero as the circuit grows, so there is no jump.
- **Many wires**: raise `MAX_ROWS` to 100 (and keep a cell cap sized so 100 wires × a few hundred columns is allowed, e.g. `MAX_CELLS` 50_000), check the Circuit Settings rows control, wire-label/wire-settings UI and the inspector still work, and measure that editing a 50-wire × 60-column circuit stays responsive on native (report frame/CPU observations; add virtualisation only if clearly needed). Check the web build too.
- Out of scope: menu items, minimap, fit-to-window (mention as a follow-up if easy).

## Acceptance criteria

- [ ] Zoom in/out/100% via buttons and shortcuts; the percentage is shown; placing, selecting and editing gates work at 50% and 200%.
- [ ] Hand tool, Space-drag and middle-drag pan the canvas; Space still types in text inputs.
- [ ] A circuit that fits the viewport is centred (per axis); a larger one is top-left anchored and scrolls, with no jump at the transition.
- [ ] While the hand tool is on or Space is held, cells show no hover effect and clicks do not place or select gates; dragging only pans.
- [ ] Opening a circuit (File > New / Open) resets zoom to 100% and scroll to the origin; edits, undo and redo keep the zoom.
- [ ] The zoom controls sit at the right of the Gate Palette tab strip (one bar, no separate zoom bar) and never overlap the circuit; top and bottom canvas margins are larger and grow gently with zoom.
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

- Centring: `ScrollCenter` centres during prepaint, from this frame's layout. A probe on the scroll area records the viewport's bounds before its children prepaint; a `Centred` element around the padded wrapper then computes `centre_margin` (whole logical pixels, per axis, zero when the content does not fit) from that viewport and the wrapper's own laid-out size and applies it with `with_element_offset`, so hit-testing and painting move together and the scroll extent is unchanged. The scroll area is a flex row with `items_start` and the wrapper is `flex_none`, so the wrapper is exactly its max-content size and the scroll extent is right in the same frame (this replaced `min_content_width`, which fed back the previous frame's width). Each frame's `CentreLayout` (viewport, content, margin) is reported back to `CircuitView`, whose `set_zoom` uses it for the zoom origin and zeroes the offset in an axis that will fit after the change.
- Jump on zoom (fixed): the margin used to be computed in `render` from the previous frame's measured content and viewport sizes (deferred `MeasuredElement` callbacks), so the first frame after a zoom, a new wire or column, or a resize drew the new size at the old margin and the next frame recentred it. The test `zoom_recentres_in_the_same_frame` showed it on the old code (zoom 2: first frame content x=855, settled x=750). Zoom, growth and window/panel resizes now place and centre the content in one frame; tests compare the first frame's content bounds with the settled ones.
- Hand tool / Space: a transparent `pan-layer` over the canvas uses `block_mouse_except_scroll`, so cells beneath get no hover or click (scroll still passes through). It carries the pan move/up handlers itself, because a parent behind an occluder is not hovered. Side effect: the overlay scrollbars cannot be dragged while the hand tool is on.
- New document: `Circuit::document_generation` increments in `replace_document`; `CircuitView` resets zoom and scroll when it changes, which covers every replace path and ignores undo/redo.
- Vertical margin: `dimensions::canvas_margin_y(zoom)` = 28 * (0.5 + 0.5 * zoom) px (constants `CANVAS_MARGIN_Y`, `CANVAS_MARGIN_Y_ZOOM_WEIGHT`); horizontal padding stays 16 px.

## Known limitations / follow-ups

- L2, L4, L6, L7 from the review were deliberately skipped (see the PR discussion).
- No gpui test compares rendered cell bounds with wire positions (the test platform has a 1.0 scale factor and debug selectors are off in release); only the snapping arithmetic is tested at scale factors 1.0 and 2.0.
- The classical-rail gap and swap erase margin do not scale with zoom.
- Cmd/Ctrl + `=`/`-`/`0`, Space-drag, middle-drag, modifier-scroll and pinch zoom were not verified running (the browser pane did not appear to deliver the shortcut keys; the native window could not be seen).
- First-click quirk: in the web bundle the first click after a zoom change sometimes only hovered and a second click worked. Not diagnosed; may be the test harness.
- Fit-to-window and a minimap are not implemented.
