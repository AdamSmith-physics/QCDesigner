# Task 041 — CZ and controlled-phase gates

## Goal and context

Add CZ and controlled phase, completing the gate families in roadmap row 9. [Issue 41](https://github.com/AdamSmith-physics/QCDesigner/issues/41)

Tasks 024 (CNOT with several controls and targets) and 039 (SWAP) built the machinery: a spanning element, shared symbol geometry in `src/layout.rs`, `symbol_button` in `src/components/cnot_button.rs`, canvas and SVG drawing from the shared geometry, wire pickers, span reservation, a versioned project file and undo/redo. Follow SWAP's patterns, which are the closest match: two wires picked in the inspector.

## Scope

- **CZ**: a dedicated gate type with exactly two distinct wires and no label. It is drawn as a control dot on each wire joined by a vertical connector across the span, using the CNOT's dot radius, connector and stroke, one spanning element `gate_size` wide, pixel-snapped as for CNOT. The wires are symmetric, so operand order carries no meaning.
- **Controlled phase**: a dedicated gate type drawn as a controlled single-qubit box: a control dot on one wire joined by a connector to a gate box on the other wire. The box contains only the angle label (plain text or LaTeX through the existing label controls, default LaTeX `\phi`). The label is the phase angle, written by the user; there is no separate angle field and angles use LaTeX commands (as for Rx/Ry/Rz).
  - Operands are ordered `[control, target]`; the roles are not symmetric.
  - The box is drawn exactly like a single-qubit gate box on the target row (same size rules, corner radius, border, label typography `LABEL_FONT_SIZE` and the same LaTeX path, padding, and measured label width that widens the column and moves neighbours, in the canvas and SVG alike).
  - The control dot is centred on the box's horizontal centre in the control row, with a connector from the dot to the box edge. The whole span is one element with one hit region, centred in its column like any box gate, so the dot lines up with other gates' centre lines.
- **Palette**: CZ and controlled-phase entries with small glyphs (two dots joined by a line for CZ; a dot joined to a small box holding a `φ` for controlled phase) and tooltips "CZ" and "Controlled phase". Place both like SWAP: marked wire first (the control, for a controlled phase), nearest legal wire second, preferring below. Disable with the reason in the tooltip only (no red text) when impossible.
- **Inspector**: CZ has First wire and Second wire pickers like SWAP's and no label controls. Controlled phase has Control and Target wire pickers and the label and LaTeX controls the single-qubit gates have. In both, choosing the other end's wire exchanges the two, an illegal span is rejected atomically with an explanation, and one successful edit is one undo step.
- **Span, hit region, hover and selected styling** behave as for CNOT and SWAP (one hit region over the whole span, white background with blue outline when selected, hover shadow). The selected border and the symbol join cleanly (see the SWAP border fixes in task 039), and the controlled-phase box is not clipped by the border.
- **SVG export** draws dots, connector and, for controlled phase, the box and its label from the shared geometry, and includes dot extents and the label in the bounds.
- **Persistence**: both types are in project files. Project version 4 holds them (version 3 builds fail with "unsupported version"); version 4 was unreleased, so the controlled-phase encoding was settled in place: ordered operands, control first, no `control_count`. Old files open; a CZ or controlled phase in version 1-3 is rejected clearly.
- Leave multi-controlled phase, CZ as a no-target CNOT variant, and CNOT behaviour for other tasks. Keep CNOT and SWAP unchanged.

## Acceptance criteria

- [ ] With a cell marked, CZ and Controlled phase palette entries place a gate on that wire and the nearest legal wire (below on a tie), and select it; a controlled phase's control is the marked wire. Entries grey out with a tooltip reason when impossible.
- [ ] CZ shows a dot on each wire joined by one connector. Controlled phase shows a control dot joined to a gate box on the other wire containing its label; a wider label widens the box and its column in canvas and SVG alike, and the element stays centred in its column.
- [ ] The inspector picks either CZ wire (First/Second) or a controlled phase's Control and Target wires; choosing the other end's wire exchanges them; an illegal span is rejected with a message and leaves the gate unchanged. Controlled phase edits its label and LaTeX flag; CZ shows neither. Edits undo and redo with stable gate identity.
- [ ] Clicking any part of the span (including the box) selects the gate. The span is reserved like CNOT's.
- [ ] Hover and selected styling match the other symbol gates with no glitches at the border or where the connector meets the box.
- [ ] Save and reopen round-trip both (controlled-phase operand order kept), existing project files still open, a new type in an older project version is rejected, and SVG export draws dots, connector, box and label in the right place with bounds included.
- [ ] CNOT, SWAP and single-qubit behaviour is unchanged.

## Verification

Run `cargo test --locked`, `cargo check --locked` (no new warnings) and `git diff --check`. Add window-free tests for placement defaults, blocked and reversed placement, wire exchange and a rejected span, layout geometry and hit region including label width and centring, SVG output, project round-trip and version rules, and undo/redo. Manually place both gates (with the control above and below the target), change wires, edit the phase label (plain and LaTeX), check selected and hover looks at several line thicknesses and gate sizes, undo, save, reopen and export, and record any manual steps not performed.

## Risks and implementation notes

Reuse the SWAP paths and shared helpers rather than duplicating them. Tests that place gates must hold `test_support::lock_ids()`. The controlled-phase box takes its width from the measured label as box gates do, so check how box gates feed measured label widths into `src/layout.rs` and the circuit view's flex layout, and keep canvas and SVG in agreement. The canvas lays the box out with flex while the dot and connector are painted with pixel snapping, so check that the connector meets the box's border with no gap or notch, including with the selected border and large corner radii.
