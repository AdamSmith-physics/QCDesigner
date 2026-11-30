# Task 019 — Cell-first placement for H and a custom single-qubit gate

## Goal and context

Replace "click an empty cell to insert a generic U" with the cell-first flow from the roadmap's placement section, for the first two gates of the Bell-circuit milestone. [Issue 19](https://github.com/AdamSmith-physics/QCDesigner/issues/19)

Today, clicking an empty cell immediately places a `GateType::SingleQubit` labelled "U" and records `last_clicked`. The bottom panel (`GateSelectorView`) only prints the last clicked coordinate. The right panel has Gate settings and Circuit settings tabs (`RootView::active_tab_ix`). `Circuit::remove_gate` exists but is unreachable. `CircuitDocument::set_rows` already refuses a resize that would orphan a gate, but the UI gives no explanation.

## Scope

- **Single-qubit presets.** H is not its own operation. It is the custom single-qubit gate (`GateType::SingleQubit`) placed with the preset label "H". The custom entry uses the preset "U". Every single-qubit gate's label and LaTeX switch are editable after placement, H included. Operations with genuinely different structure, such as CNOT, remain separate `GateType`s. This is a user product decision made after the first review.
- **Pending cell.** Clicking an empty cell sets a pending cell and clears any gate selection. It does not place a gate. Mark the pending cell by showing its faint add-gate button in a faint blue, persistently, not only on hover. Do not highlight its row or column. Clicking the same empty cell again or clicking empty canvas background clears it. Replace `last_clicked` with this pending-cell state.
- **Palette.** Turn the bottom panel into a gate palette with H and Custom (U) entries. Each entry looks like a single-qubit gate box with its label inside. The palette's look is fixed and does not follow the figure's render settings. Each entry has a hover tooltip naming the gate, such as "Hadamard" or "Custom single-qubit gate". The layout can be simple; it will be refined later. When there is no pending cell, disable the entries visibly and show a short explanation, such as "Click an empty cell to place a gate". Choosing an entry places a single-qubit gate with that preset label at the pending cell, selects it, clears the pending cell and switches the right panel to the Gate settings tab.
- **Selection.** Clicking any existing gate selects it, clears the pending cell and switches the right panel to Gate settings. Clicking another gate switches the selection. Clicking the canvas background deselects.
- **Inspector.** Gate settings shows the selected gate's type. For single-qubit gates it shows the editable label and LaTeX switch, as today. Add a "Delete gate" button that calls `Circuit::remove_gate` and remove its `#[allow(dead_code)]`. A Delete/Backspace shortcut for the selected gate is optional. If you add one, it must not fire while a text input has focus.
- **Resize feedback.** When a row decrease is refused because a gate occupies the last row, show a brief explanation in Circuit settings, and keep the input showing the real row count. If a shrink succeeds and the pending cell falls outside the grid, clear the pending cell.

Out of scope: CNOT and other gate families, the controlled-gate role-assignment rules, column-count editing, SVG export, undo, and serialization.

## Acceptance criteria

- [ ] Clicking an empty cell shows that cell's add-gate button in faint blue, highlights no row or column, and places nothing. The palette entries become enabled.
- [ ] With no pending cell, the palette entries are visibly disabled and an explanation is shown.
- [ ] Palette entries look like single-qubit gate boxes labelled H and U, independent of render settings, and show a tooltip naming the gate on hover.
- [ ] Choosing H or Custom places a single-qubit gate labelled "H" or "U" at the pending cell. The new gate is selected, the blue pending marker clears, and the right panel shows Gate settings for it.
- [ ] Every single-qubit gate's label, including a placed H's, can be edited in plain text and LaTeX as before.
- [ ] Clicking a gate selects it and clears any pending cell. Clicking another gate switches the selection. Clicking the background clears selection and pending cell.
- [ ] Deleting the selected gate removes it from the canvas, clears the selection and its cached label, and leaves the cell empty and clickable.
- [ ] A refused row decrease leaves every gate visible and shows an explanation. A successful shrink never leaves a pending cell outside the grid.
- [ ] Keep invariants from task 017: every gate in the document has a label entity, placement is atomic, and rejected placements don't consume IDs.

## Verification

From the task worktree:

- `cargo test`, `cargo check` and `git diff --check`. `cargo check` must produce no new warnings. The existing `set_font_size` and `Gate.operation` warnings may remain unless your change resolves them.
- Window-free tests for:
  - placement with a preset label, such as "H" and "U", and editing that label afterwards;
  - editor state transitions: pending cell set and cleared, selection switches, place-from-pending selects the new gate and clears pending, removal clears selection and label, and a shrink clears an out-of-range pending cell.

  Where `Circuit` needs `&mut App` because of label entities, either use GPUI's test app context if gpui-kit exposes one, or extract the pure state transitions into a window-free type and test that. Any new `CircuitDocument` test that places gates must hold the module's `ID_LOCK`.
- Manual check with `cargo run`: build H on wire 0, column 0, and a custom gate relabelled with LaTeX on wire 1, column 1. Switch selection between them, delete one, then try shrinking the rows onto an occupied wire. Report anything you could not verify interactively.

## Risks and implementation notes

- Click propagation: gate and cell handlers call `cx.stop_propagation()` so the mouse-up deselect handler on CircuitView's root div doesn't immediately undo them. Keep that behaviour for the palette and inspector controls.
- Switching the right-panel tab requires `RootView` to react to selection changes. Prefer observing the `Circuit` entity or emitting an event over sharing mutable view state.
- Keep the label-entity invariant on every placement path. Don't recompile LaTeX per frame.
- Keep the change scoped. Don't introduce shared layout geometry; that belongs to the CNOT task.
