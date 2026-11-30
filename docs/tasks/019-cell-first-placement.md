# Task 019 — Cell-first placement for H and a custom single-qubit gate

## Goal and context

Replace "click an empty cell to insert a generic U" with the cell-first flow from the roadmap's placement section, for the first two gates of the Bell-circuit milestone. [Issue 19](https://github.com/AdamSmith-physics/QCDesigner/issues/19)

Today, clicking an empty cell immediately places a `GateType::SingleQubit` labelled "U" and records `last_clicked`. The bottom panel (`GateSelectorView`) only prints the last clicked coordinate. The right panel has Gate settings and Circuit settings tabs (`RootView::active_tab_ix`). `Circuit::remove_gate` exists but is unreachable. `CircuitDocument::set_rows` already refuses a resize that would orphan a gate, but the UI gives no explanation.

## Scope

- **Typed gates.** Add a Hadamard operation alongside the custom single-qubit gate. Default labels come from the operation: H → "H", custom → "U". H's label is fixed; the custom gate's label and LaTeX switch stay editable.
- **Pending cell.** Clicking an empty cell sets a pending cell and clears any gate selection. It does not place a gate. Highlight the pending cell's wire (row) and column on the canvas. Clicking the same empty cell again or clicking empty canvas background clears it. Replace `last_clicked` with this pending-cell state.
- **Palette.** Turn the bottom panel into a gate palette with H and Custom (U) entries. When there is no pending cell, disable the entries and show a short explanation, such as "Click an empty cell to place a gate". Choosing an entry places that gate at the pending cell, selects it, clears the pending cell and switches the right panel to the Gate settings tab.
- **Selection.** Clicking any existing gate selects it, clears the pending cell and switches the right panel to Gate settings. Clicking another gate switches the selection. Clicking the canvas background deselects.
- **Inspector.** Gate settings shows the selected gate's type. For the custom gate it shows the editable label and LaTeX switch, as today. Add a "Delete gate" button that calls `Circuit::remove_gate` and remove its `#[allow(dead_code)]`. A Delete/Backspace shortcut for the selected gate is optional. If you add one, it must not fire while a text input has focus.
- **Resize feedback.** When a row decrease is refused because a gate occupies the last row, show a brief explanation in Circuit settings, and keep the input showing the real row count. If a shrink succeeds and the pending cell falls outside the grid, clear the pending cell.

Out of scope: CNOT and other gate families, the controlled-gate role-assignment rules, column-count editing, SVG export, undo, and serialization.

## Acceptance criteria

- [ ] Clicking an empty cell highlights its wire and column and places nothing. The palette entries become enabled.
- [ ] With no pending cell, the palette entries are disabled and an explanation is shown.
- [ ] Choosing H or Custom places that gate at the pending cell. The new gate is selected, the pending highlight clears, and the right panel shows Gate settings for it.
- [ ] The H gate renders "H" and its label cannot be edited. The custom gate renders "U" by default, and editing its label in plain text and LaTeX works as before.
- [ ] Clicking a gate selects it and clears any pending cell. Clicking another gate switches the selection. Clicking the background clears selection and pending cell.
- [ ] Deleting the selected gate removes it from the canvas, clears the selection and its cached label, and leaves the cell empty and clickable.
- [ ] A refused row decrease leaves every gate visible and shows an explanation. A successful shrink never leaves a pending cell outside the grid.
- [ ] Keep invariants from task 017: every gate in the document has a label entity, placement is atomic, and rejected placements don't consume IDs.

## Verification

From the task worktree:

- `cargo test`, `cargo check` and `git diff --check`. `cargo check` must produce no new warnings. The existing `set_font_size` and `Gate.operation` warnings may remain unless your change resolves them.
- Window-free tests for:
  - per-operation default labels;
  - H label immutability, if enforced in the model;
  - editor state transitions: pending cell set and cleared, selection switches, place-from-pending selects the new gate and clears pending, removal clears selection and label, and a shrink clears an out-of-range pending cell.

  Where `Circuit` needs `&mut App` because of label entities, either use GPUI's test app context if gpui-kit exposes one, or extract the pure state transitions into a window-free type and test that. Any new `CircuitDocument` test that places gates must hold the module's `ID_LOCK`.
- Manual check with `cargo run`: build H on wire 0, column 0, and a custom gate relabelled with LaTeX on wire 1, column 1. Switch selection between them, delete one, then try shrinking the rows onto an occupied wire. Report anything you could not verify interactively.

## Risks and implementation notes

- Click propagation: gate and cell handlers call `cx.stop_propagation()` so the mouse-up deselect handler on CircuitView's root div doesn't immediately undo them. Keep that behaviour for the palette and inspector controls.
- Switching the right-panel tab requires `RootView` to react to selection changes. Prefer observing the `Circuit` entity or emitting an event over sharing mutable view state.
- Keep the label-entity invariant on every placement path. Don't recompile LaTeX per frame.
- Keep the change scoped. Don't introduce shared layout geometry; that belongs to the CNOT task.
