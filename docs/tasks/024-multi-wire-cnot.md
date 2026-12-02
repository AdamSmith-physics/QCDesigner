# Task 024 — Generalise CNOT to multiple controls and targets

## Goal and context

Let one controlled-X operation span several control and target wires. Two controls and one target express Toffoli. [Issue 24](https://github.com/AdamSmith-physics/QCDesigner/issues/24)

## Scope

Extend CNOT roles, inspector, canvas, SVG, undo/redo and project persistence. Keep single-qubit presets and the cell-first initial CNOT placement. CZ, SWAP and controlled phase are follow-up tasks.

## Acceptance criteria

- New CNOTs start with the clicked wire as control and the nearest legal target, preferring the wire below. The inspector lets users assign each wire as control, target or unused. Keep the existing convenient swap for the two-wire case.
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

With at least four wires, place CNOT and add a second control on an unused wire. Assign another unused wire as a target. Check that undo and redo update both the diagram and inspector. Try blocking an attempted span with another gate. Save, reopen, and export SVG to verify the roles and symbol positions.

The headless tests exercise the editor action, document, layout, project file, and SVG paths. A deterministic test compares the inspector's precomputed role choices with the document validator. A live inspector click and scroll check remains manual.
