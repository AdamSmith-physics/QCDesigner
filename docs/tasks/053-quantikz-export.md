# Task 053 — Export editable Quantikz LaTeX

## Goal and context

Let users get an editable LaTeX `quantikz` environment for a circuit, to paste into a paper. Roadmap row 13. [Issue 53](https://github.com/AdamSmith-physics/QCDesigner/issues/53)

The editor already exports SVG (`src/svg_export.rs`, Export button in `src/views/root_view.rs`) from the window-free `CircuitDocument` (`src/models/circuit_document.rs`: rows, columns, gates with operands, `control_count`, labels, `render_latex`, swap and connection styles, `classical_output`; wire labels with `classical`). The new exporter must be window-free too (it needs no text measurement) so it can be unit-tested.

## Scope

- Add a window-free module (e.g. `src/quantikz_export.rs`) with a function from `&CircuitDocument` to the LaTeX source or an explicit error naming the gate or feature that cannot be translated (gate type, column and wire). Output only the `quantikz` environment (`\begin{quantikz} … \end{quantikz}`), one line per wire and one `&`-separated cell per column, with `\\` row ends, readable indentation and a short comment header naming the generator and the packages needed (`quantikz`; note that `\ket` etc. come from the user's own macros, so emit plain `\left|0\right\rangle`-style math instead of custom macros).
- Gate mapping (use the real quantikz commands; consult the quantikz manual from memory carefully, and prefer well-known forms):
  - Single-qubit gates, including presets and rotations: `\gate{label}`. Plain-text labels are wrapped with `\text{…}` and special characters escaped; LaTeX labels are emitted as math as typed.
  - CNOT with any number of controls and targets: `\ctrl{k}` on each control wired by relative offset to the next connected wire, `\targ{}` on each target, so the connected span matches the editor (controls and targets on one connector).
  - CZ: `\ctrl{k}` plus `\control{}`. SWAP: `\swap{k}` plus `\targX{}` (the crossing display style has no quantikz equivalent; export the standard form and say so in a comment, not as an error).
  - Controlled phase: `\ctrl{k}` plus `\gate{label}` on the target. RXX, RYY, RZZ and labeled multi-qubit blocks: `\gate[n]{label}` on the topmost wire of a contiguous span (check how the editor models non-contiguous blocks and either use `wires=` options or return a clear unsupported error).
  - Measurement: `\meter{}`. A wire that is classical (from the start, or after the first measurement with classical output enabled) is declared with the `wire types={c,q,...}` environment option (from the start) or `\setwiretype{c}` in the cell after the meter (the current manual has no `\qw`/`\cw`; empty cells stay empty), matching the canvas semantics of task 049 (`docs/tasks/049-measurement-wires.md`).
  - Reset and anything else without a mapping: return an unsupported error that names it. Do not guess.
- Wire labels: `\lstick{…}` in the first cell (plain text wrapped like gate labels, LaTeX as typed, including `|0\rangle`). Unlabeled wires have an empty first cell.
- Empty cells stay empty and cells covered by a multi-wire gate or connector are handled as quantikz expects. Trailing empty columns are cropped as SVG export crops unused outer columns (follow its rule), keeping a final closing cell.
- UI: the title bar has a single Export button (same icon, label and ghost style) that opens a dropdown menu of formats, "SVG" and "LaTeX (Quantikz)", defined by the `EXPORT_FORMATS` table in `src/views/root_view.rs` with labels in `src/utils/constants.rs` so a new format is a one-line addition. SVG runs the existing export; LaTeX commits any wire label draft, builds the source and saves it to a `.tex` file through the same save dialog pattern as SVG export, with a notification naming an unsupported operation when translation fails. Also copy-to-clipboard is optional; leave it out unless trivial.
- Leave TikZ export, OpenQASM and measurement feedback (row 14) for other tasks. Do not change project files or any drawing code.

## Acceptance criteria

- [ ] A Bell circuit (H on wire 0, CNOT control 0 target 1) exports a valid quantikz body with the right number of rows and columns.
- [ ] Each gate family above exports to the intended quantikz command, including multiple controls and targets, SWAP, CZ, controlled phase, multi-wire blocks and rotations, and measurements with classical wires and wire labels such as `|0\rangle`.
- [ ] LaTeX special characters in plain-text labels are escaped, LaTeX labels pass through unchanged, and empty labels do not break the table.
- [ ] An unsupported feature returns a clear error naming it (and the UI shows it); supported circuits never produce an error except for the listed approximations: a multi-wire block that skips a wire, a CNOT with a single control strictly between targets on both sides, and Reset. These are deliberate (quantikz boxes cover consecutive wires, and `\ctrl` reaches in one direction only).
- [ ] The Export button opens a menu with SVG and LaTeX (Quantikz); SVG behaves as before, and the LaTeX choice writes a `.tex` file, cancelling the dialog writes nothing, and no existing SVG, project or drawing behaviour changes.

## Verification

Run `cargo test --locked`, `cargo check --locked` and `git diff --check`. Add window-free tests for the Bell circuit, each gate family, multiple controls and targets, spans that cross other wires, escaping, wire labels, classical wires and the unsupported errors. Compile a representative circuit: `pdflatex` exists on this machine at `/Library/TeX/texbin/pdflatex`, but `quantikz.sty` may be missing (`kpsewhich quantikz.sty`). Add an `#[ignore]`d or skip-if-missing test that compiles representative output when `pdflatex` and `quantikz.sty` are both present, and record in the final report whether it could be run. Manually export the Bell circuit and a measured circuit from the UI and compile them if the package is available; record any step not performed.

## Risks and implementation notes

Quantikz is the one external contract here: be careful about relative offsets for `\ctrl{k}` (positive down, negative up), about `\gate[n]` covering following rows, about empty cells under multi-wire gates and about `\\` placement on the last row. Document any deliberate approximation in comments and in the final report. Keep the exporter independent of GPUI so the tests run headless.
