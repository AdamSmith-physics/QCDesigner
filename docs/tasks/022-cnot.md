# Task 022 — CNOT placement, drawing and inspection with shared layout

## Goal and context

Finish the editor side of the Bell-circuit milestone. A user should be able to place H on wire 0, then place a CNOT in the next column with wire 0 as control and wire 1 as target. The user can then swap the operands in the inspector and swap them back. [Issue 22](https://github.com/AdamSmith-physics/QCDesigner/issues/22)

This task also introduces the shared layout geometry that SVG export (task 5) will reuse, so the canvas and the exported figure agree.

Current state after task 019:
- `CircuitView` renders each column as a flex column of per-cell buttons.
- Wires are painted on a background canvas, assuming every row is `gate_size` tall plus `row_gap`.
- Column widths come from flexbox: each gate box has `min_w(gate_size)` and grows with its label.
- `CircuitDocument::gate_at` already reports a gate on every row of its span. As a result, a multi-wire gate would currently render one button per spanned row.
- `GateType::CNOT` exists, and the document accepts it with 2 operands, in the order `[control, target]`.
- The palette (`GateSelectorView`) places single-qubit presets via `Circuit::place_at_pending(label, cx)`.

## Scope

### Shared layout (window-free)
- Add a layout module, for example `src/layout.rs` or `src/models/layout.rs`. It is a pure function that takes the document, its `RenderSettings` and per-gate label sizes, and returns geometry in logical pixels:
  - wire centre y for each row, and wire x-extent;
  - x and width for each column. A column's width is the widest single-qubit gate box in it, with a minimum of `gate_size`. A box's width is its label size plus padding, at least `gate_size`;
  - bounds for each gate: single-qubit gates get a box; CNOT gets the control dot centre and radius, the target circle centre and radius, and the connector segment;
  - hit regions mapping rectangles to `GateId`, plus a lookup from a point to a gate, if any. Every part of a CNOT (dot, connector, target) maps to the same gate;
  - the bounds of the empty-cell buttons.
- Label sizes are passed to the layout function as plain data, for example `HashMap<GateId, Size>`, so it stays testable without a window. Producing those sizes in the app is deferred to SVG export (task 5), which is their first consumer. That means measuring plain-text labels with GPUI's text system when they change, and exposing `LatexLabel`'s compiled size. While the flex grid sizes boxes itself, nothing in the app needs them.
- Choose CNOT symbol proportions relative to `gate_size` and `line_thickness`, and keep them as named constants. Suggested values: control dot radius about `0.12 × gate_size`; target circle radius about `0.3 × gate_size`, stroked with `line_thickness` and with a plus inside. A CNOT occupies no extra column width beyond `gate_size`.

### Canvas
This section was revised after a user decision during implementation: keep the existing flex grid rather than rendering from the layout module.
- `CircuitView` keeps its flex columns. A multi-wire gate is one element at the top row of its span, `gate_size` wide and `span_height` tall. The rows it covers produce no element, so they show no add-gate buttons. Single-qubit boxes and add-gate buttons are unchanged.
- The CNOT symbol inside that element comes from the same helper as the layout module (`layout::cnot_symbol`), so the canvas and the export can't drift. The layout module mirrors the flex grid's geometry for export and tests, and does not yet drive the canvas.
- Keep LaTeX labels as the existing `LatexLabel` entities, not recompiled per frame.
- Every part of a CNOT selects it. A selected CNOT shows the same selection colour as a selected box, applied to its dot, connector and target.
- Keep the pending-cell marker, selection, background deselect and click-propagation behaviour from task 019.
- Visual parity with today's single-qubit rendering is the goal: box size, border, corner radius, wire thickness and spacing should look the same as before.

### Placement
- Add a CNOT palette entry, styled like the others. Label it with a small CNOT glyph or "CX", whichever is clearer, with the tooltip "CNOT".
- Placing a CNOT at a marked cell makes that wire the control. The target is the nearest wire in that column for which the span from control to target is free, preferring the wire below on a tie.
  - Because a span must contain no other gate, this reduces to: the wire directly below if it exists and is free, otherwise the wire directly above if it exists and is free.
- When there is no legal target, disable the CNOT entry and show the reason, for example "CNOT needs a free wire directly above or below". This happens on a 1-wire circuit, or when both neighbours are occupied.
- Placement selects the new CNOT and switches to Gate settings, as for other gates.
- Every placement path must still create the gate's label entity. A CNOT has no visible label, but keep the invariant, or restructure it explicitly and document the new rule.

### Inspector
- For a CNOT, show named **Control** and **Target** wire fields and a **Swap control and target** button, plus Delete. Show no label or LaTeX controls.
- Use any suitable gpui-kit control for the wire fields: a number input, stepper or dropdown. Show wires 0-indexed or 1-indexed, but be consistent with any wire numbering already shown in the app.
- Reassigning an operand is atomic. Reject the change, keep the gate unchanged and explain why when:
  - the new wire equals the other operand;
  - it is outside the grid;
  - the new span would overlap another gate in the column.
- Swapping is always legal, because the span is unchanged.
- Add a document method for operand reassignment, for example `set_operands(id, Vec<usize>) -> Result<(), PlacementError>`. It must check the span excluding the gate itself, and must not change the gate's ID.

### Model
- The document keeps operand order (`[control, target]`) separate from the span. Resizing rows must still refuse to orphan any wire a CNOT spans.

### User feedback round (after manual testing)
These items supersede earlier text where they conflict.
- **Palette disabled state:** draw disabled entries at full opacity in a light grey for the border, label and glyph strokes, instead of reducing opacity. Overlapping strokes in the CNOT glyph must not darken. Centre the palette CNOT glyph's connector exactly on its control dot.
- **Hover feedback:**
  - When a CNOT is hovered, fill its whole element area (`gate_size` × span height) with the white gate background and show a drop shadow behind it.
  - The whole CNOT element area is its hit region, replacing the separate dot, connector and target regions. Update `layout` hit regions and tests to match.
  - Make the hover shadow on all gate buttons softer: lower intensity and smaller blur.
  - The selected CNOT keeps the selection colour.
- **Marked cell:** the pending cell's add-gate button keeps its faint-blue marker but shows no "+" or hover change.
- **Operand picker:** replace the Control and Target number inputs with two rows of small connected toggle buttons, one per wire, labelled with wire numbers from 0. The current wire stays pressed.
  - Choosing the other operand's wire swaps control and target.
  - Disable wires that would make the span cross another gate, with a tooltip saying why.
  - Keep **Swap control and target** and **Delete gate**.
  - Keep `set_operands` as the single atomic path, and keep a visible explanation if a change is still rejected.
  - Check gpui-kit for a button group or toggle group before building one.
- **LaTeX label width:** turning on "Render as LaTeX" for a short label like "H" makes the box noticeably wider than plain text. Find the cause, for example whitespace or margins in the Typst/SVG output, or padding that applies differently to LaTeX. Fix it so a LaTeX label's box width tracks its visible glyph width, adjusting padding or trimming as appropriate.
- **Out of scope, tracked separately:** multiple controls and targets (#24) and dark mode with a fixed white canvas (#25).

### Second user feedback round
- **LaTeX font size:** LaTeX labels use the same font size as plain-text labels, so set `LATEX_FONT_SIZE` to the plain-text label size; don't hard-code a separate value. A user-adjustable label font size is tracked in #26.
- **Selected CNOT:** show the white background with the blue selection outline, like a selected gate box. The CNOT symbol itself stays black.
- **Stable symbol size:** stepping line thickness by 0.5 must not make the control dot or target ring visibly grow and shrink.
  - Circles and rings are anti-aliased, so they don't need whole-pixel snapping. Centre them exactly on the snapped wire's centre and keep their size fixed, a function of `gate_size` only.
  - Let only the ring's stroke width follow line thickness.
  - Straight parts (wires, connector, plus arms) keep the shared GPUI snapping rule.
- **Label padding:** reduce the horizontal label padding slightly, for example `LABEL_PADDING` from 8 to 6. Keep it shared between `gate_button` and `layout`.

### Out of scope
- SVG export.
- Other controlled gates (CZ, Toffoli and others).
- Undo.
- Saving.
- Column-count editing.
- The follow-ups in issue #21.

## Acceptance criteria

- [ ] Bell circuit: H on wire 0, column 0; mark wire 0, column 1; choose CNOT. The control dot is on wire 0, the target on wire 1, a connector joins them, and the CNOT is selected with Gate settings showing Control 0 and Target 1, or the 1-indexed equivalent.
- [ ] Clicking the dot, the connector or the target selects the same CNOT. Clicking the background deselects it.
- [ ] Swap puts the dot on wire 1 and the target on wire 0. Swapping again restores the original.
- [ ] Setting the target to a wire whose span would cross another gate, or to the control's wire, is rejected with an explanation, and the gate is unchanged. A legal reassignment on a 3+ wire circuit updates the drawing, for example control 0 and target 2 across an empty wire 1.
- [ ] Marking wire 2 of a 3-wire circuit and choosing CNOT targets wire 1, the wire above. With both neighbours occupied, or on a 1-wire circuit, the CNOT entry is disabled and gives a reason.
- [ ] Cells within a CNOT's span show no add-gate button. Shrinking rows onto a CNOT's wires is refused with the existing notice.
- [ ] Deleting a CNOT frees its whole span.
- [ ] Single-qubit gates look and behave as before: box sizing, wide and LaTeX labels widening their column, selection, label editing, pending marker and palette.
- [ ] The layout module has no GPUI window dependency and is covered by tests.
- [ ] Disabled palette entries are light grey at full opacity, and the CNOT glyph is centred on its dot.
- [ ] Hovering a CNOT shows a white background over its whole area with a soft shadow. Clicking anywhere in that area selects it. Gate hover shadows are softer.
- [ ] The marked cell shows no "+" on hover.
- [ ] Control and Target are chosen from per-wire toggle buttons. Choosing the other operand's wire swaps them, and illegal wires are disabled with a reason.
- [ ] A short LaTeX label such as "H" is about as wide as its plain-text equivalent.
- [ ] LaTeX and plain-text labels use the same font size.
- [ ] A selected CNOT shows a white background with a blue outline, and its symbol stays black.
- [ ] Stepping line thickness never makes the control dot or target ring change size, only the ring's stroke width.
- [ ] Gate label padding is slightly smaller, and the layout tests are updated to match.

## Verification

From the task worktree:

- `cargo test`, `cargo check` (no new warnings beyond `set_font_size`), `git diff --check` and `cargo build`. Launch the app briefly to confirm it starts.
- Window-free tests:
  - **Layout:**
    - wire centres and column x-positions for a default grid;
    - a wide label widening only its own column;
    - CNOT geometry for both operand orders, with the dot and target on the correct wires and the connector spanning them;
    - every hit region of a CNOT resolving to its ID;
    - points in gaps resolving to no gate.
  - **Placement:**
    - target below by default;
    - target above at the bottom wire;
    - no target when both neighbours are occupied or there is 1 wire;
    - the occupied span is reserved.
  - **Reassignment:**
    - swap;
    - a legal move;
    - rejection on the same wire, outside the grid, or overlap, leaving the gate unchanged and its ID stable.
- Manual (`cargo run`): the Bell circuit scenario, swap and swap back, a rejected reassignment, a 3-wire CNOT across an empty wire, delete, and a single-qubit gate with a wide LaTeX label next to a CNOT. Report anything you could not verify interactively.

## Risks and implementation notes

- The CNOT is a new spanning element inside the existing flex grid, and the layout module must mirror that grid exactly.
  - Keep the single-qubit visuals unchanged, and compare them against `main` side by side when you can.
  - Keep `ScrollCenter` and `MeasuredElement` working: content width must still feed horizontal scrolling and centring.
- Keep the layout function pure; label sizes arrive as data. Plain-text measurement is deferred to task 5. The layout tests use hand-computed expectations, so they cannot detect drift from the real flex grid. Task 5 should compare the layout against GPUI's resolved bounds, or share the padding, gap and centring rules with `CircuitView`.
- Click propagation: every gate, cell and CNOT-element handler must stop propagation, so the CircuitView root's mouse-up deselect does not undo it.
- Tests that place gates must hold `test_support::lock_ids()`.
- Keep `RenderSettings` unchanged unless the change is strictly needed. Put new symbol proportions in constants.
- If the spanning-element approach hits a blocking GPUI limitation, stop and report it with options rather than working around it silently.
