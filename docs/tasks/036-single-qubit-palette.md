# Task 036 — Standard single-qubit palette

## Goal and context

Offer the standard single-qubit gates so common circuits can be drawn without retyping labels. Roadmap row 8. [Issue 36](https://github.com/AdamSmith-physics/QCDesigner/issues/36)

Today the palette has H, a custom U and CNOT. Per the user's earlier decision, fixed gates are not separate types: each is a `GateType::SingleQubit` placed with a preset label that stays editable (H is already this). Rotations additionally carry an angle that is stored apart from the display label.

## Scope

- **Fixed presets** (label, tooltip): I ("Identity"), X ("Pauli-X"), Y ("Pauli-Y"), Z ("Pauli-Z"), S ("S, phase π/2"), S† ("S†, inverse of S"), T ("T, π/8 phase"), T† ("T†, inverse of T"), alongside the existing H and U. Place them like H does today. Plain-text labels (`S†` as Unicode) unless the worker shows that LaTeX is needed.
- **Rotations Rx, Ry, Rz**: add an optional rotation to `Gate`, e.g. `rotation: Option<Rotation>` with an axis (X, Y, Z) and an angle stored as free text so symbolic values work (default `θ`; examples `π/2`, `θ`, `\pi/4`). The angle is the stored parameter; the label is only what is drawn. A rotation is placed with the label `R_x(θ)` style rendered through the existing LaTeX path (`render_latex` true), using the axis letter and the current angle.
- **Inspector**: a rotation gate shows an angle field in addition to the label, LaTeX toggle and wire picker. Editing the angle updates the stored angle and, while the label still equals the label generated from the previous axis and angle, regenerates the label. Once the user edits the label by hand, later angle edits leave it alone.
- **Palette layout**: group fixed gates and rotations so the palette stays usable at the panel width (wrap rows, or two rows). Keep the disabled style and tooltips already used. Palette boxes show the preset label like a drawn gate, rotations as `R_x` etc., not the full `R_x(θ)`.
- **Persistence and export**: save and reopen the rotation. Old project files without it must still load, with `rotation` absent. SVG export keeps drawing the label and needs no new geometry.
- **Undo/redo and labels**: an angle edit is one committed undo step like other property edits; the compiled-label cache refreshes when the label changes.
- Leave for other tasks: validating or evaluating angles numerically, controlled rotations (row 9), RXX/RYY/RZZ (row 10), and any exporter that interprets the angle.

## Acceptance criteria

- [ ] With a cell marked, each palette entry places a single-qubit gate labelled I, X, Y, Z, S, S†, T, T†, Rx, Ry or Rz and selects it, as H does today. Tooltips name each gate.
- [ ] A fixed preset's label stays editable. Editing the label never changes the gate type.
- [ ] A rotation gate stores its axis and angle separately from the label. Editing the angle in the inspector updates the stored angle and, only while the label is still the generated one, the drawn label. A hand-edited label is not overwritten by later angle edits.
- [ ] The inspector shows the angle field only for rotation gates.
- [ ] The palette fits at the default panel width, and disabled entries (no marked cell) look as before.
- [ ] Rotation gates survive save and reopen. A project file from before this change still opens.
- [ ] Angle edits and placements undo and redo in single steps; gate IDs and selection behave as for other edits.
- [ ] SVG export of a circuit with fixed and rotation gates draws the labels, including LaTeX ones, in the right cells. Existing H, U and CNOT behaviour is unchanged.

## Verification

Run `cargo test --locked`, `cargo check --locked` (no new warnings) and `git diff --check`. Add window-free tests for placing each preset, the rotation's stored angle, label regeneration and its stop after a manual label edit, rejected edits, undo/redo of an angle edit, and project round-trip including an old file without the field. Manually place each gate, edit a rotation angle and label, save and reopen, export, and undo. Record manual steps not performed.

## Risks and implementation notes

`Gate` fields are `pub(super)` with the document as the mutation point; keep the angle edit going through `Circuit` so history records it with the same coalescing used for labels (see `src/models/history.rs` and `set_selected_label`). `place_at_pending(operation, label, cx)` takes a label only, so introduce a small preset description (operation, label, optional rotation axis, LaTeX flag, tooltip) rather than more positional arguments, and let the palette iterate a table of them. Check `tex2typst_rs` handles `R_x(\theta)` and `\pi/2`; Greek letters typed as Unicode should also work. Project files carry a version number in `src/project_file.rs`; add the field as optional so the version need not change unless the worker finds a reason.
