# Task 051 — Measurement can end a wire, and a reset restarts it

**Status:** implemented on `feature/051-wire-lifetime`, awaiting review. The canvas rendering has not been checked in a running editor.

## Goal and context

Today a measurement either leaves its wire quantum (classical output off) or turns the rest of the wire classical (classical output on). Papers also draw a measurement that simply ends the quantum wire, with a fresh qubit prepared on the same row later (for example ancilla reuse). This task adds that ending and a way to restart the row. It covers both increments of [issue #51](https://github.com/AdamSmith-physics/QCDesigner/issues/51) and roadmap row 14a. The owner chose:

- A measurement can **end** the quantum wire. Nothing is drawn on that row after the meter until a reset (no line).
- A **Reset** gate restarts the wire with an explicit initial-state marker, an editable label such as `|0⟩` or `|+⟩`. After it the wire is quantum again.

## Definitions

A wire has a state in each column: quantum, classical or inactive (not drawn).

- Starts quantum, or classical when its wire label says so (unchanged).
- A measurement with output "classical" turns it classical after the meter (unchanged). With output "quantum" it stays quantum (unchanged). With new output **"End wire"** it is inactive after the meter, until a Reset.
- A Reset in column c makes the wire quantum from column c onward, regardless of the earlier state (quantum, inactive or, as a design decision recorded in the notes below, classical). The Reset marker occupies its own cell and draws the label immediately left of the restarted line.
- A Reset on a wire that is already quantum is allowed and is the standard mid-circuit reset: draw the same marker, with a short break in the line before it where the previous state ended.
- A later End or classical meter again changes the state, so a row may have several lifetimes.

Existing behaviour that must keep working: classical wires from labels, classical-output meters, routed results and feedback conditions, blocking rules for gates on classical wires, and all existing project files.

## Scope

- Model: replace the meter's two-state output by three states (quantum, classical, end) while keeping the saved `classical_output` boolean readable. A per-wire state timeline in `CircuitDocument` generalises `classical_start`/`is_classical_at` and drives placement validation. Gates cannot be placed on classical or inactive cells; a placement that needs such a cell reports the reason in the existing notice style, never a silent refusal. Moving, deleting, or changing a meter or Reset must keep every later gate, routed result and condition valid, or be blocked with a notice, as the existing blockers already do. Each edit is one undo step.
- `GateType::Reset` already exists as an unfinished stub (used only by a Quantikz "unsupported" test). Finish it as a single-wire gate, add its palette entry and inspector (editable initial-state label with LaTeX support, preset `|0⟩`), and update that test.
- A routed measurement result still needs a classical destination wire. A meter that ends its wire may route its result. Resetting a wire that is a routed-result destination is blocked with a notice unless the wire is classical-by-label throughout; decide the simplest safe rule and document it.
- Canvas, SVG and Quantikz all draw: the ended wire stops at the meter symbol; inactive cells have no line; the Reset marker and restarted line. Use the shared layout in `src/layout.rs` so the three outputs agree. PNG, JPEG and PDF follow from the SVG.
- Project file: bump the version, save the new meter output and Reset gate, and load old files unchanged. Reject malformed files (a gate in an inactive span, a Reset with the wrong operand count) with a clear error, never a panic.
- Tests for the timeline, placement and blockers, round-trips, undo, layout, SVG and Quantikz output, and loading older versions. The Quantikz output for a representative circuit must compile with pdfLaTeX when it is installed.
- Update `docs/ROADMAP.md` (row 14a done; row 14b stays later) and this spec's status.

Out of scope: the wire-end quantum/classical toggle button (row 14b); other gate types. If the Reset-on-classical rule cannot be made simple, block it with a notice and record it for a follow-up instead of inventing semantics.

## Acceptance criteria

- [ ] A measurement's inspector offers Quantum, Classical and End wire. With End wire the canvas, SVG and Quantikz show the wire stopping at the meter, with no line after it.
- [ ] A Reset can be placed on a wire after an end (and on a live wire), shows its editable label, and the quantum line restarts after it in the canvas, SVG and Quantikz.
- [ ] Gates cannot be placed in an inactive span; the editor says why. Palette entries are disabled with the reason where no legal placement exists, matching existing behaviour.
- [ ] Edits that would strand a later gate, routed result or condition are blocked with a visible notice; undo and redo restore the previous state in one step.
- [ ] Existing projects (versions 1–11) open and look exactly as before; new projects round-trip; malformed ones fail without a panic.
- [ ] The three outputs agree on geometry for the same document (shared layout), checked by tests.
- [ ] The full test suite passes, including the pdfLaTeX compile test with a circuit that has an ended and restarted wire.

## Verification

From the task worktree, always with `< /dev/null` and `--locked`: `cargo test --locked`, `cargo build --release --locked`, `git diff --check main...HEAD`. Manual: build a circuit with a meter that ends a wire, a Reset after it, and a gate after the reset; check the canvas, then export SVG and Quantikz and compare.

## Risks and implementation notes

This touches the model, layout, canvas, SVG, Quantikz and project file, so keep one change reviewable: land the model and timeline first, then rendering. Do not break the shared-layout rule between canvas and exports. Quantikz has no native "inactive cell"; an empty cell and `\lstick{...}` on a later column are the likely tools, so verify with pdfLaTeX. The loader's lenient mode (for old files with gates after a classical meter) must not become a way to load gates in an inactive span from new files.

## Implementation notes and decisions

- **Timeline.** `CircuitDocument::wire_state(wire, column)` gives the state a gate in that cell acts on. A meter changes the wire from the next column; a Reset restarts it in its own column; the latest change wins, and a Reset beats a meter taking effect in the same column. `classical_start` is gone; `is_classical_at` remains.
- **Edit checks.** Placing, moving, deleting or changing a meter or Reset is applied to a copy of the document and refused if it creates a rule violation the document did not already have (a gate on a classical or ended wire, a Reset on a classical wire, a routed result whose destination is not classical). Comparing against the existing violations keeps legacy files, which may hold gates after a classical-output meter, editable.
- **Reset on a classical wire is blocked** (decision recorded as the spec allows): a Reset is refused on any cell that is classical, whether from the wire label or an earlier classical-output meter, with the existing "wire is classical" notice and a disabled palette entry. This makes the routed-destination rule trivial, because a destination wire is classical there and cannot be reset; a Reset can only appear before the classical meter that feeds a result. Allowing a classical-to-quantum restart is left for a follow-up if wanted.
- **Default output.** A new meter still defaults to classical output, falling back to quantum when that would strand a later gate or Reset. It never defaults to End.
- **Saved form.** Version 12 writes `meter_output` (`quantum`, `classical`, `end`) and keeps `classical_output` (true only for classical) so the old boolean stays readable. On load, `meter_output` wins and a disagreeing `classical_output` is rejected. Loading checks only for gates on an ended wire and Resets on a classical wire, so a legacy file with gates after a classical meter still opens and re-saves.
- **Reset cell geometry.** The Reset label sits centred in its own borderless cell, sized like a gate box. The wire has a gap across that cell and the quantum line restarts at its right edge, in the canvas and SVG. Quantikz has no way to break a wire partway, so a Reset on a live wire there leaves the whole segment before the label blank (a recorded approximation, also noted in the exporter). An ended wire matches in all three.
- **Shared layout.** `layout::wire_transitions`, `wire_runs` and `clip_runs` turn the document's lifetime events into the drawn runs for SVG; the canvas feeds the same `wire_runs` and `clip_runs` with transition positions it measures from its laid-out elements.
- **Quantikz.** Wire type `n` (no wire) is set in the cell after an ending meter. A Reset is `\lstick{label}` in its own cell, entered with type `n`, and the next cell switches back to `q`. A `\setwiretype` is written only where the type entering a cell differs from the previous cell's.
- **Follow-ups.** Row 14b (wire-end toggle) is untouched. A classical-to-quantum Reset is not supported. The canvas has no distinct visual for an ended cell other than the missing wire.
- **End tick.** A Reset on a live quantum wire adds a small vertical bar (half a gate tall, one line thick) abutting the left edge of the Reset cell, in the canvas and SVG (`layout::wire_end_tick`). A wire ended by a meter gets none, because a bar beside the meter box would read as part of its border. Quantikz has no equivalent and omits the bar (recorded approximation).
- **Reset hover.** On the canvas a Reset fills with the gate background on hover and when selected, like a CNOT.
