# Task 129 — Multi-select, copy, cut, paste, duplicate

## Goal and context

Issue #129. The editor selects one gate at a time (see `src/models/editor_state.rs`, `src/views/circuit_view.rs`, `src/models/circuit.rs` with its history/undo and `record()`/`fit_columns`). Making figures needs duplicating and moving blocks of gates.

## Scope

1. **Multi-select:** a rectangular marquee drag on empty canvas selects all gates (and their wire-spanning parts, e.g. CNOT control+target counts as one gate) whose cells are inside the rectangle; Shift-click adds/removes a gate from the selection; Cmd/Ctrl-A selects all. The existing single-select, properties panel and Delete behaviour must keep working (properties panel shows nothing or a multi-selection note for several gates). The marquee must not conflict with the hand tool, Space-pan, middle-drag pan or zoom (task 107, merged): while panning is active the marquee is off.
2. **Clipboard actions** on the selection: Copy (Cmd/Ctrl-C), Cut (Cmd/Ctrl-X), Paste (Cmd/Ctrl-V), Duplicate (Cmd/Ctrl-D), Delete (existing key deletes all selected). Use an internal clipboard of gate definitions with relative positions (column/row offsets); optionally also write a text/JSON form to the system clipboard if simple. Paste places the block with its top-left at the selected/last-clicked cell (or the first free position right of the existing content if none), refuses with a notification if it would not fit the wire count, collides with occupied cells, or exceeds limits (MAX_ROWS/MAX_CELLS); grid grows automatically (task 106 `fit_columns`). Each action is a single undo step. Pasted gates become the new selection. Preserve wire-related data (classical conditions refer to wires; copy only references that stay valid, drop/neutralise others and say so in the notification).
3. **Menu and shortcuts:** add Cut/Copy/Paste/Duplicate/Select All to the native Edit menu (see `menu_bar()` / `bind_keys` in `src/app.rs`; bind keys BEFORE `set_menus`; give new key bindings the `EDITOR_CONTEXT` key context so they never take priority over text fields, never a context-less global binding — a past context-less Escape binding swallowed keys in dialogs). Text inputs must still handle Cut/Copy/Paste themselves when focused (the Edit menu's standard OS actions already do; do not break them).

## Acceptance criteria

- [ ] Marquee and Shift-click multi-select work; single-click selection unchanged.
- [ ] Copy/Cut/Paste/Duplicate/Delete on multi-selections work, each a single undo step, with fit_columns growth in the same step.
- [ ] Pasting that does not fit or collides gives a notification and changes nothing.
- [ ] Unit tests for selection geometry, paste placement/collision, undo behaviour, wire-limit handling; goldens/exports unchanged.
- [ ] `cargo +1.100.1 test --release --locked` and the wasm check pass.

## Verification

Cargo with `--locked` and `< /dev/null`. Say plainly what you could not verify in the real app (mouse interaction, menu, shortcuts).

## Risks and implementation notes

Other tasks in flight: 127 (panel width), 128 (palette groups), 130 (fit-to-window: adds an action in `circuit_view.rs` and `app.rs` View menu). Expect small merge conflicts in `circuit_view.rs` and `app.rs`; keep edits localized and put new logic in new modules where possible (e.g. `src/models/selection.rs`, `src/models/clipboard.rs`). This is the largest of the four: be careful and test thoroughly.

## Implementation notes

- Paste with no pending cell and no selection keeps the block's original top row (so cut then paste acts as a move) and goes to the first free column right of all gates. With a selection, Paste and Duplicate go right of the selection at its top row (`Gate::span`, which excludes a condition wire).
- An empty Shift-marquee changes nothing.

## Known limitations

- A conditioned gate is selected by a marquee only if its condition wire is inside the rectangle too.
- A drag of more than a few pixels that starts and ends inside a wire-end chip or wire label is treated as a marquee-end click and ignored; it does not toggle or edit.
- The system clipboard is not written; the clipboard is internal to the app.
