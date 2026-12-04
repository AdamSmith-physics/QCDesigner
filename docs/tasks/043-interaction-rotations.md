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

## Connection styles

Make operand wires distinguishable from unconnected wires that pass through a spanning box. Add a per-gate Style choice using the SWAP control pattern. Default to **Wire breaks**, with a clear gap between each unconnected wire and both sides of the box. Size the gap and its vertical clearance to stay legible at maximum stroke thickness. Offer **Connection markers**, with black semicircular tabs at the entrance and exit of each connected wire. Keep connected wires intact in either style. Keep the gate box border and label legible, including when selected or hovered.

Apply the same connection geometry in the canvas and SVG. Check close neighboring gates and tight spacing so an indicator cannot corrupt neighboring symbols. Preserve selection, full span reservation, and logical operands. Persist style in version 5, defaulting files without the field to Wire breaks, and make style changes undoable. Keep the shared drawing rules usable by the upcoming general multi-qubit block without adding that gate here.

Verify a rotation on adjacent wires and another with one or more intermediate wires, both styles, all three presets, maximum line thickness, and SVG and project round trips. Check the canvas where feasible and record any visual checks still outstanding.

Cap interaction-box corner radius against the marker footprint so endpoint tabs stay on straight box edges at minimum gate size and maximum line thickness. Use the same effective radius for canvas and SVG; ordinary single-wire boxes retain their existing corner setting.
