# Task 036 — Standard single-qubit palette

## Goal and context

Offer the standard single-qubit gates so common circuits can be drawn without retyping labels. Roadmap row 8. [Issue 36](https://github.com/AdamSmith-physics/QCDesigner/issues/36)

Today the palette has H, a custom U and CNOT. Per the user's earlier decision, fixed gates are not separate types: each is a `GateType::SingleQubit` placed with a preset label that stays editable (H is already this). Rotations are the same, with a LaTeX label whose angle is part of the label text.

## Scope

- **Fixed presets** (label, tooltip): I ("Identity"), X ("Pauli-X"), Y ("Pauli-Y"), Z ("Pauli-Z"), S ("S, phase π/2"), S† ("S†, inverse of S"), T ("T, π/8 phase"), T† ("T†, inverse of T"), alongside the existing H and U. Place them like H does today. Plain-text labels (`S†` as Unicode) unless the worker shows that LaTeX is needed.
- **Rotations Rx, Ry, Rz**: presets of `GateType::SingleQubit` with `render_latex` true and the default label `R_x(\theta)` (similarly y, z). There is no separate angle: the user edits the angle as part of the label, using LaTeX such as `\pi/2`.
- **Palette layout**: group fixed gates and rotations so the palette stays usable at the panel width (wrap rows, or two rows). Keep the disabled style and tooltips already used. Palette boxes show the preset label like a drawn gate, rotations as `R_x` etc., not the full `R_x(\theta)`; the axis letter is palette-only preset data.
- **Persistence and export**: the project format is unchanged; presets save and reopen as ordinary labelled gates. SVG export keeps drawing the label and needs no new geometry.
- Leave for other tasks: validating or evaluating angles, controlled rotations (row 9), RXX/RYY/RZZ (row 10), and any exporter that interprets the angle.

## Acceptance criteria

- [ ] With a cell marked, each palette entry places a single-qubit gate labelled I, X, Y, Z, S, S†, T, T†, Rx, Ry or Rz and selects it, as H does today. Tooltips name each gate.
- [ ] A fixed preset's label stays editable. Editing the label never changes the gate type.
- [ ] The palette fits at the default panel width, and disabled entries (no marked cell) look as before.
- [ ] Preset gates, including rotations, survive save and reopen with the existing project format.
- [ ] Placements undo and redo in single steps; gate IDs and selection behave as for other edits.
- [ ] SVG export of a circuit with fixed and rotation gates draws the labels, including LaTeX ones, in the right cells. Existing H, U and CNOT behaviour is unchanged.

## Verification

Run `cargo test --locked`, `cargo check --locked` (no new warnings) and `git diff --check`. Add window-free tests for placing each preset and for label edits keeping the gate type, plus an SVG export test with LaTeX rotation labels. Manually place each gate, edit a rotation's label, save and reopen, export, and undo. Record manual steps not performed.

## Risks and implementation notes

`place_at_pending(operation, label, cx)` took a label only, so introduce a small preset description (operation, label, LaTeX flag, palette-only axis subscript, tooltip) rather than more positional arguments, and let the palette iterate a table of them. Check `tex2typst_rs` handles `R_x(\theta)` and `\pi/2`. The project file format stays at version 1 with no new fields.
