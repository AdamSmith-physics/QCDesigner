# Task 039 — SWAP gate

## Goal and context

Add the SWAP gate so exchange operations can be drawn. First of the remaining row 9 gates. [Issue 39](https://github.com/AdamSmith-physics/QCDesigner/issues/39)

CNOT already supports several controls and targets (task 024), with a spanning element, shared symbol geometry in `src/layout.rs`, canvas drawing, SVG output and a versioned project file. SWAP reuses those paths. CZ and controlled phase are the next task.

## Scope

- Add a dedicated SWAP gate type with exactly two distinct operands. The two wires are symmetric, so there is no control/target distinction and operand order carries no meaning.
- Draw a cross (×) on each of its two wires joined by a vertical connector across the span, in the CNOT's style: the same stroke width, a single spanning element `gate_size` wide, pixel-snapped straight parts, and the same hover and selected treatment (white background with blue outline when selected). Size the cross to match the CNOT target circle's footprint.
- Palette: add a SWAP entry with a small glyph (two crosses joined by a line) and tooltip "SWAP". Place it like CNOT: the marked wire first, then the nearest legal wire, preferring the one below. Disable the entry, with the reason in its tooltip only (no red text), when no legal placement exists, as CNOT does.
- Inspector: when a SWAP is selected, show a wire picker for its two wires. Choosing a wire for one end moves it, and choosing the wire already held by the other end exchanges them (as the single-role CNOT picker did). Reject a change that would collide with another gate's span atomically and explain why, as CNOT does. One successful edit is one undo step.
- Reserve the full span in the column and keep one hit region over it, as for CNOT.
- SVG export draws the crosses and connector from the shared geometry, and includes stroke extents in the bounds.
- Persist SWAP in project files. Old files must still open. Choose a project version bump or a new gate type name so older builds fail clearly on files they cannot read, following the approach task 024 used for its schema.
- **User feedback round.** (a) Make the crosses slightly smaller (about 15% less than the CNOT target footprint they matched; update the geometry, glyph and tests). (b) Add a second display style, "Crossing wires", chosen per gate in the inspector with a two-option control (Cross, Crossing wires); Cross stays the default. In Crossing style the two wires swap place inside the gate's column: each wire leaves the column's left edge on its own row and reaches the other's row at the right edge along a smooth S-shaped spline (e.g. a cubic Bézier with horizontal tangents at both ends), and the two strands cross at the middle. One strand passes over the other, which is interrupted by a small white gap on either side of the crossing, drawn the way a hand-made figure shows it. For a non-adjacent SWAP, every wire between the two operand wires is also interrupted by a small white gap where each strand crosses it, so the SWAP strands read as passing over them. Use the circuit's line thickness; the canvas background behind figures is white, so white patches are acceptable on the canvas, and in SVG export draw the same breaks (white-stroked or gap segments) so the figure matches. Hover, selection and hit region (one rectangle over the whole span) behave as for the cross style. Persist the style per gate (optional field, default Cross, so project version 3 remains as is) and make style changes one undo step.
- SWAP carries no label. Leave CZ, controlled phase, controlled-SWAP and multi-wire SWAP for other tasks.

## Acceptance criteria

- [ ] With a cell marked, the SWAP palette entry places a SWAP on that wire and the nearest legal wire (below on a tie) and selects it. The entry is greyed out with a tooltip reason when impossible.
- [ ] The canvas shows a cross on each wire joined by one connector, with CNOT-consistent hover and selection styling and no wire misalignment.
- [ ] The inspector picks either wire; choosing the other end's wire exchanges them; an illegal span is rejected with a message and leaves the gate unchanged.
- [ ] Clicking any part of the span selects the SWAP. The span is reserved like a CNOT's.
- [ ] Undo and redo restore placement and wire edits with stable gate identity.
- [ ] Save and reopen round-trip a SWAP, existing project files still open, and SVG export draws it in the right place with stroke bounds included.
- [ ] Existing gate behaviour is unchanged.

- [ ] (Feedback) The crosses are about 15% smaller. A SWAP can be switched in the inspector to Crossing wires: smooth splines that cross, one strand with a small white break, and a break in any intermediate wire. SVG shows the same. The style persists, defaults to Cross, and undoes in one step.

## Verification

Run `cargo test --locked`, `cargo check --locked` (no new warnings) and `git diff --check`. Add window-free tests for placement defaults, blocked and reversed placement, wire reassignment including the exchange and a rejected span, layout geometry and hit region, SVG output, project round-trip and undo/redo. Manually place a SWAP, change each wire, undo, save, reopen and export, and record any manual steps not performed.

## Risks and implementation notes

Reuse the CNOT paths in `src/models/{gate,circuit_document,editor_state,circuit}.rs`, `src/layout.rs`, `src/components/cnot_button.rs`, `src/views/{circuit_view,gate_selector_view,gate_settings_view}.rs`, `src/svg_export.rs` and `src/project_file.rs` rather than duplicating them; extract shared helpers where it keeps the CNOT code intact. Existing tests that place gates must hold `test_support::lock_ids()`. `GateType::TwoQubit` exists but is unused; prefer a new dedicated variant for SWAP and decide whether to leave `TwoQubit` alone.
