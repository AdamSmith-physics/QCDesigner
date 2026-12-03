# Task 041 — CZ and controlled-phase gates

## Goal and context

Add CZ and controlled phase, completing the gate families in roadmap row 9. [Issue 41](https://github.com/AdamSmith-physics/QCDesigner/issues/41)

Tasks 024 (CNOT with several controls and targets) and 039 (SWAP) built the machinery: spanning element `gate_size` wide, shared symbol geometry in `src/layout.rs`, `symbol_button` in `src/components/cnot_button.rs`, canvas and SVG drawing from the shared geometry, wire pickers, span reservation, a versioned project file (currently version 3) and undo/redo. Follow SWAP's patterns, which is the closest match: two symmetric wires picked in the inspector.

## Scope

- **CZ**: a dedicated gate type with exactly two distinct wires and no label. It is drawn as a control dot on each wire joined by a vertical connector across the span, using the CNOT's dot radius, connector and stroke, one spanning element, pixel-snapped as for CNOT. The wires are symmetric, so operand order carries no meaning.
- **Controlled phase**: a dedicated gate type, drawn as CZ is, plus an editable label (plain text or LaTeX through the existing label controls, default LaTeX `\phi`) drawn beside the connector, to the right of it and vertically centred on the span. The label is the phase angle, written by the user; there is no separate angle field and angles use LaTeX commands (as for Rx/Ry/Rz). The element must be wide enough for the label: take its measured width as input to the layout like box gates do, so wide labels widen the column and neighbours move accordingly, in the canvas and SVG alike. Keep the connector at a fixed distance from the element's left side so dots stay aligned with other CNOT/CZ-style symbols in neighbouring columns, and keep the label's typography identical to gate labels (`LABEL_FONT_SIZE`, same LaTeX path).
- **Palette**: add CZ and controlled-phase entries with small glyphs (two dots joined by a line; the phase one with a small `φ`) and tooltips "CZ" and "Controlled phase". Place both like SWAP: marked wire first, nearest legal wire second, preferring below. Disable with the reason in the tooltip only (no red text) when impossible.
- **Inspector**: First wire and Second wire pickers like SWAP's (choosing the other end's wire exchanges them; an illegal span is rejected atomically with an explanation; one successful edit is one undo step). Controlled phase also shows the label and LaTeX controls the single-qubit gates have. CZ shows no label controls.
- **Span, hit region, hover and selected styling** behave as for CNOT and SWAP (one hit region over the whole span, white background with blue outline when selected, hover shadow). Take care that the selected border and the symbol join cleanly (see the SWAP border fixes in task 039) and that the label is not clipped by the border.
- **SVG export** draws the dots, connector and label from the shared geometry, and includes dot extents and the label in the bounds.
- **Persistence**: add both types to project files. Old files must open; a CZ or controlled phase in an older project version must be rejected clearly, and older builds must fail clearly on files they cannot read (follow task 039's choice: version 3 already exists, so decide whether these types need version 4 and justify it).
- Leave multi-controlled phase, CZ as a no-target CNOT variant, and CNOT behaviour for other tasks. Keep CNOT and SWAP unchanged.

## Acceptance criteria

- [ ] With a cell marked, CZ and Controlled phase palette entries place a gate on that wire and the nearest legal wire (below on a tie), and select it; entries grey out with a tooltip reason when impossible.
- [ ] The canvas shows a dot on each wire joined by one connector. Controlled phase also shows its label beside the connector; a wider label widens its column in canvas and SVG alike.
- [ ] The inspector picks either wire; choosing the other end's wire exchanges them; an illegal span is rejected with a message and leaves the gate unchanged. Controlled phase edits its label and LaTeX flag; CZ shows neither. Edits undo and redo with stable gate identity.
- [ ] Clicking any part of the span (and the label) selects the gate. The span is reserved like CNOT's.
- [ ] Hover and selected styling match the other symbol gates with no glitches at the border.
- [ ] Save and reopen round-trip both, existing project files still open, a new type in an older project version is rejected, and SVG export draws dots, connector and label in the right place with bounds included.
- [ ] CNOT, SWAP and single-qubit behaviour is unchanged.

## Verification

Run `cargo test --locked`, `cargo check --locked` (no new warnings) and `git diff --check`. Add window-free tests for placement defaults, blocked and reversed placement, wire exchange and a rejected span, layout geometry and hit region including label width, SVG output, project round-trip and version rules, and undo/redo. Manually place both gates, change wires, edit the phase label (plain and LaTeX), check selected and hover looks at several line thicknesses and gate sizes, undo, save, reopen and export, and record any manual steps not performed.

## User feedback round: controlled phase is a controlled box

The dot-dot-plus-label drawing is not the standard controlled-phase symbol. Replace it: a controlled phase is a controlled single-qubit box, i.e. a control dot on one wire joined by a connector to a gate box on the other wire, and the box contains only the angle label (default LaTeX `\phi`). CZ keeps its dot-dot symbol.

- Operands are ordered `[control, target]` and the roles are not symmetric. The inspector uses Control and Target wire pickers like the old single-role CNOT picker (choosing the other role's wire exchanges them, an illegal span is rejected atomically, one edit is one undo step), plus the label and LaTeX controls. CZ keeps the symmetric First/Second wire pickers.
- The box is drawn exactly like a single-qubit gate box on the target row (same size rules, corner radius, border, label typography and padding, and the width follows the measured label width like gate boxes), with the control dot centred on the box's horizontal centre in the control row and a connector from the dot to the box edge. The whole span is one element with one hit region, and the element is centred in its column like any box gate, so the dot lines up with other gates' centre lines. This also removes the old "fixed connector offset" misalignment: delete the fixed `phase_label_offset` approach, the label backing and the label-beside-connector layout.
- Hover and selected styling follow the other spanning symbols (white background, blue outline around the span). Keep the selected border from notching the symbol or clipping the box.
- Update the layout, canvas, SVG, palette glyph (a dot joined to a small box with a φ), tooltips (keep "Controlled phase"), persistence and tests. Project version stays 4: that version is not released yet, so change the controlled-phase encoding in place (ordered operands, control first, no `control_count` needed) and keep v1-3 rejection and old-build behaviour.
- Remove everything specific to the discarded design (label-beside-connector geometry, `phase_label_offset`, the label backing rects and the tests for them).

## Risks and implementation notes

Reuse the SWAP paths and shared helpers rather than duplicating them. Tests that place gates must hold `test_support::lock_ids()`. The label affects column width, so check how box gates feed measured label widths into `src/layout.rs` and the circuit view's flex layout, and keep canvas and SVG in agreement. Decide the label's placement relative to the span carefully (right of the connector, vertically centred) and keep it from overlapping wires: a white background behind the label that matches the figure background is acceptable if wires cross it.
