# Task 043 — Add RXX, RYY, and RZZ interaction rotations

## Goal and context

Add standard two-qubit interaction rotations to the figure editor. [Issue 43](https://github.com/AdamSmith-physics/QCDesigner/issues/43)

## Scope

Add typed RXX, RYY, and RZZ operations across the palette, document, inspector, canvas, SVG, undo and redo, and project files. Draw each as one labeled box across its two wires and any wires between them. General multi-qubit blocks are a follow-up.

## Acceptance criteria

- Each preset uses the marked wire and nearest legal neighbor, preferring below. It reserves the whole span and is selected after placement. Disabled choices explain why in a tooltip.
- The inspector exposes First wire and Second wire using the existing pair picker, plus the editable display label and LaTeX toggle. Default labels are math notation with the corresponding XX, YY, or ZZ subscript and theta. As with single-wire rotations and controlled phase, the angle lives in the label. Treat the two wires symmetrically. Illegal span edits preserve the previous state, and valid edits undo and redo.
- One box spans the pair in both the canvas and SVG. Center the label in it, use standard box styling and width rules, and make the full box selectable. Wide labels widen their column in each rendering path.
- Save and reopen all three kinds, labels, and wire selections. Follow the existing project version policy, adding version 5 and opening versions 1–4. Reject rotation operations in older schema versions.
- Update roadmap row 10 to record the rotations and leave general multi-qubit blocks next.

## Verification

Run cargo test --locked, cargo check --locked, and git diff --check. Add focused headless tests for all three types, blocked placement or reassignment, span geometry with a wide label and reversed wire order, SVG output, version rules and reload, and undo and redo. Exercise the live editor if feasible and report remaining manual checks.

## Risks and implementation notes

Reuse pair placement, wire pickers and existing gate-box styling. Keep the canvas flex grid and shared logical geometry aligned. Hold the test gate-ID lock in tests that place gates.
