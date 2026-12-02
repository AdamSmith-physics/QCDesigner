# Task 024 — Generalise CNOT to multiple controls and targets

## Goal and context

Let one controlled-X operation span several control and target wires. Two controls and one target express Toffoli. [Issue 24](https://github.com/AdamSmith-physics/QCDesigner/issues/24)

## Scope

Extend CNOT roles, inspector, canvas, SVG, undo/redo and project persistence. Keep single-qubit presets and the cell-first initial CNOT placement. CZ, SWAP and controlled phase are follow-up tasks.

## Acceptance criteria

- New CNOTs start with the clicked wire as control and the nearest legal target, preferring the wire below. The inspector groups numbered wire buttons under Control and Target. Each group has its own Allow multiple switch. In single mode a click moves the operand, and choosing the other sole operand swaps their wires. In multiple mode a click adds or removes a wire. A role's only wire stays shown as selected, not disabled, but cannot be removed; its tooltip explains that one wire is required.
- In multiple mode, clicking a wire held by the other role moves it to the clicked role. It is blocked, with an explanatory tooltip, only if the other role would be left empty. Single mode keeps move and swap behaviour and does not take wires from a multi-wire role. CNOT still requires at least one control and one target; a zero-target or zero-control form (CZ) is deferred.
- Switches are inspector-only. Loading or restoring several wires in a role enables its switch, and users must deselect extras before turning it off.
- Require at least one distinct wire in each role. Reserve the full span in the column. Reject an illegal role change atomically and explain why. Each successful role edit is one undo step and keeps gate identity.
- Canvas and SVG show every control dot and target symbol on one connector and preserve the full span as one hit region. Include all stroked rings in SVG bounds.
- Preserve existing version 1 .qcd files and the ordered meaning of their two operands. Persist generalized roles explicitly in a versioned schema so older builds fail clearly on any new schema they cannot read. Support save/open/undo/redo of generalized gates.
- Update the roadmap to mark the single-qubit palette complete and identify controlled and exchange gates as the active milestone.

## Verification

Run cargo test --locked, cargo check --locked and git diff --check. Cover legacy project loading, generalized round trips, illegal role and span edits, Toffoli, multiple targets, hit geometry, SVG output and undo/redo. Exercise actual inspector placement and role editing where feasible and report manual checks still outstanding.

## Risks and implementation notes

Keep role identity separate from visual wire order. Reuse CNOT symbol proportions and the existing pixel snapping rules. Keep single-wire selection and project persistence interactions compatible.

## Project compatibility

Version 2 stores CNOT's ordered `operands` with a required `control_count` defining where target wires start. A version 1 CNOT has exactly two operands. The first remains the control and the second remains the target.

## Manual verification

With at least four wires, place CNOT. Move its sole control, then choose the target wire to swap the two operands. Enable Allow multiple for Control and add a second control. Enable it for Target and add a second target. Check that the sole wire in a role looks selected and does nothing when clicked. With Allow multiple on, click a wire in the other role's group and check it converts, and that converting a role's last wire is blocked with a tooltip. Check that a switch stays on until its extra wires are deselected. Narrow the inspector and scroll a numbered picker horizontally. Check that undo and redo update both the diagram and inspector. Try blocking an attempted span with another gate. Save, reopen, and export SVG to verify the roles and symbol positions.

The headless tests exercise the editor action, document, layout, project file, and SVG paths. A deterministic test compares the inspector's precomputed role choices with the document validator, and covers role conversion, the cannot-empty-the-other-role block, and the selected-but-unremovable display state. A live inspector click and scroll check remains manual.
