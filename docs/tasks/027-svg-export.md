# Task 027 — Export circuit figures as standalone SVG

## Goal and context

Build a Bell circuit in the editor and save a paper-ready SVG. Task 022 provides CNOT and window-free diagram geometry while keeping the GPUI flex grid. [Issue 27](https://github.com/AdamSmith-physics/QCDesigner/issues/27)

## Scope

Add a native Rust SVG writer and connect the title-bar Export button to GPUI's save dialog. Reuse the shared layout and the CNOT geometry. Measure plain labels with the same GPUI font and text settings as the editor and use vector data and dimensions from the existing compiled LaTeX labels.

## Acceptance criteria

- The saved SVG opens independently with wires, box gates, labels, and CNOTs. Gate positions, spacing, stroke thickness and label sizing match the canvas in logical pixels. Preserve the radius and operand order of CNOT symbols.
- Crop unused outer columns with the configured wire padding. Preserve interior gaps and all wires. Export an empty circuit as wires. Omit hover and selection effects and insertion controls.
- Add an 8 logical pixel transparent margin on each edge of the final SVG viewport. Preserve the gate positions and wire endpoints inside the margin.
- Keep LaTeX vector assets self-contained and XML-escape user plain text. Repeated math labels render independently. Surface export errors and handle cancellation without writing a file.
- Preserve GPUI flex layout and existing editing behavior.

## Verification

Run cargo test --locked, cargo check --locked, and git diff --check. Test empty output, viewport margins, crop and gaps, special characters, wide labels, and reversed CNOT geometry. Open a representative SVG independently and compare the actual canvas and file where feasible. Record any unverified UI steps.

## Risks and implementation notes

Check the flex sizing rules and live label typography against the layout module. Keep rendering data reusable and avoid compiling labels on each frame. Use the shared target cache if helpful.

## Verification notes

The independent Quick Look check used a generated figure with two identical LaTeX labels and a reversed, nonadjacent CNOT. The browser or figure editor supplies the plain-text font and may substitute it on a different system. Coordinates and text widths use the editor's logical pixel measurements. Display-specific stroke snapping is left to the SVG renderer.

The GPUI save dialog and a side-by-side comparison against live flex bounds remain manual checks. To verify them, use a circuit with a wide text label, a LaTeX label and a CNOT, select the CNOT, and export. Repeat with reversed operands and cancel once to confirm the dialog leaves no new file.
