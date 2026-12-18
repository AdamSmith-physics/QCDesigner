# Task 118 — Compact wire label buttons

## Goal and context

Issue #118. The per-wire label buttons at the left of the canvas are large; with up to 100 wires (task 107) they dominate. Make them compact, in the style of the small connected buttons already used for the result (classical) wires.

## Scope

- Find the wire label buttons in `src/views/circuit_view.rs` and related components (`src/components/`). Make them smaller and visually consistent with the connected result-wire buttons, still showing the label (e.g. q0, c0 or the custom label), still clickable to edit as now, and scaling sensibly with zoom (see `RenderSettings::scaled`).
- Keep wire/gate alignment exact at every zoom (device-pixel snapping, task 107). Keep row heights unchanged.

## Acceptance criteria

- [ ] Wire labels are visibly more compact, legible at 100% and not clipped at 50% and 200%.
- [ ] Editing a wire label, adding/removing wires and result wires work as before.
- [ ] Exports are unchanged (SVG/PDF/LaTeX goldens pass).
- [ ] `cargo +1.100.1 test --release --locked` and the wasm check pass.

## Verification

Cargo with `--locked` and `< /dev/null`. Add tests for any sizing logic. Say plainly what you could not verify visually.

## Risks and implementation notes

Tasks 109 and 117 edit `src/views/root_view.rs`; keep your changes to the canvas/wire-label code.
