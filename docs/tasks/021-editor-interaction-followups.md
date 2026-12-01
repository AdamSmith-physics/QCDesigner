# Task 021 — Editor interaction follow-ups

## Goal and context

Fix the pre-existing editor interaction problems found while reviewing task 019. [Issue 21](https://github.com/AdamSmith-physics/QCDesigner/issues/21)

## Scope

- Canvas cells, gates, CNOT parts and palette entries (`add_gate_button.rs`, `gate_button.rs`, `cnot_button.rs`, `circuit_view.rs`, `gate_selector_view.rs`) act on a proper click: mouse-down and mouse-up on the same element. A divider drag released over the canvas must not clear the marked cell or selection.
- Unsaved label text in `GateSettingsView` survives unrelated `Circuit` notifications (for example the LaTeX toggle) and is committed on blur, as one undo step through the existing label commit path.
- Enforce one row limit in the model, shared by the + button and typed input.
- Delete and Backspace remove the selected gate as one undo step, and do nothing while a text input has focus.
- Remove the `set_font_size` dead-code warning in `src/components/latex_label.rs`.

Leave column resizing and other undo/redo behaviour alone.

## Acceptance criteria

- [ ] Pressing on one cell and releasing on another changes nothing. A normal click behaves as before for cells, gates, CNOT parts and palette entries.
- [ ] Typing a label and toggling LaTeX keeps the typed text. Blur commits it once.
- [ ] A typed row count above the limit is rejected like the + button, and a rejected edit records no history.
- [ ] Delete and Backspace remove the selected gate only when no input is focused. Undo restores it.
- [ ] `cargo check --locked` no longer warns about `set_font_size`.

## Verification

Run `cargo test --locked`, `cargo check --locked` and `git diff --check`. Add window-free tests for the row limit. Manually verify each acceptance item in the app, and record any step not performed.

## Risks and implementation notes

Keep model rules in the model, not the views. Check that stopping propagation in the palette still works with the new click handling. Check that blur-commit does not double-record with Enter.

Loading a project does not apply the 10-row cap; this is deliberate and out of scope.
