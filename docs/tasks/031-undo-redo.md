# Task 031 — Undo and redo for circuit edits

## Goal and context

Let users reverse and reapply edits while building a figure. Roadmap row 7. [Issue 31](https://github.com/AdamSmith-physics/QCDesigner/issues/31)

## Scope

Add a window-free history of document snapshots or commands, owned by the circuit model next to the document and kept out of project files. Record one undo step for each gate placement, gate deletion, committed gate property edit (operands, label, LaTeX toggle), row resize, and committed circuit setting edit (gate size, line thickness, corner radius, row and column gaps). Expose Undo and Redo from the Edit menu with Cmd/Ctrl+Z and Shift+Cmd/Ctrl+Shift+Z. Leave column resizing, multi-step grouping beyond one committed edit, and persisting history for other tasks.

## Acceptance criteria

- [ ] Undo restores the exact previous document, and Redo reapplies it, for every recorded edit kind above.
- [ ] Continuous input such as typing a label coalesces into one step per committed edit, not one per keystroke.
- [ ] After undo or redo the selection stays on a gate that still exists, otherwise it clears. The pending cell is cleared if it is no longer valid. Both settings panels and the compiled-label cache refresh to match.
- [ ] A new edit after an undo discards the redo stack. Failed or rejected edits, such as an illegal reassignment, record nothing.
- [ ] Opening a project or starting a new circuit clears history. Saving does not.
- [ ] Menu items are disabled when there is nothing to undo or redo. Gate IDs stay stable across undo and redo so selection and hit regions remain valid.
- [ ] Existing placement, SVG export and project round-trip behaviour is unchanged.

## Verification

Run `cargo test --locked`, `cargo check --locked` and `git diff --check`. Add window-free tests covering each edit kind, redo invalidation, a rejected edit, label coalescing, selection restore and history reset on load. Manually build the Bell circuit, undo and redo each step, delete the selected gate and undo, resize rows and undo, and edit a setting and undo. Record any manual steps not performed.

## Risks and implementation notes

Choose between whole-document snapshots (simple, small documents with at most 10,000 cells) and commands. Snapshots must preserve gate IDs. Label edits arrive per keystroke through `set_selected_label`, so define the commit point explicitly. `replace_document` in `src/models/circuit.rs` is the load path that must reset history.
