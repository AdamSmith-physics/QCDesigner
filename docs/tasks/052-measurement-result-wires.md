# Task 052 — Route measurement results to separate classical wires

## Goal and context

A measurement can currently only turn its own wire classical. Let a Measurement optionally send its result to a different, explicit destination wire, drawn as a vertical double-line connector from the meter to that wire. This is groundwork for measurement feedback (roadmap item 14). [Issue 52](https://github.com/AdamSmith-physics/QCDesigner/issues/52)

## Scope

Model (`src/models/gate.rs`, `circuit_document.rs`, `circuit.rs`):
- Add `result_wire: Option<usize>` to `Gate`, meaningful only for `GateType::Measurement` (default `None`). It must differ from the measured wire and lie inside the grid.
- A measurement with a result wire occupies every cell in its column from the measured wire to the result wire, inclusive. Extend `Gate::span()` to include it so placement, `gate_at`, `set_rows` and occupancy checks follow the existing span rules. Setting a result wire that would overlap another gate in that column is rejected and leaves the gate unchanged. Deleting the measurement clears the routing. A resize may not hide a result wire.
- Add `CircuitDocument::set_result_wire(id, Option<usize>) -> Result<(), PlacementError>` plus a `CircuitModel`/editor method for the selected gate that records one undo step.
- Classical wires: a wire is classical if its label's `classical` switch is on, or from the column after a Measurement with `classical_output` on that wire (the earliest such meter). Gates are blocked on classical wires: no gate may have a classical wire as an operand (a control line passing over one is fine). So a classical-output meter blocks later gates on its wire until its output is switched off. A new meter placed before a later gate on its wire starts with output off, so placement always works (one history step); with no later gate on its wire it defaults to output on. Moving a meter with output on onto a wire with later gates is refused.
- Result destinations: a result may go to a wire that is classical in its column, either from its label or because an earlier meter made it classical. Routing to a wire that is quantum in that column is refused with no change. The destination needs no transition of its own.
- The "Classical wire" switch is refused while gates use the wire or a measurement routes to it. Switching a meter's output off is refused while a routed result depends on its wire. Moving a measured wire is refused if it would strand a routed result, for a meter with output on or one that is routed. Deleting a meter is refused, with a notice, while a later routed result depends on its wire.
- Clearing a result route resets its connector end to Arrow, so a cleared-and-rerouted measurement matches its saved form.
- Project loading reads wire labels after the gates, so older files with gates on a classical wire still open. The measured wire's own continuation is governed by `classical_output` as before.

Inspector (`src/views/gate_settings_view.rs`): for a selected Measurement, show a "Result wire" choice (None or any other wire) that disables or reports an illegal destination.

Rendering: canvas (`src/views/circuit_view.rs` and components), shared geometry in `src/layout.rs`, `src/svg_export.rs` and `src/quantikz_export.rs` all draw or emit the connector. SVG and canvas share geometry. Quantikz uses the `quantikz` vertical classical wire syntax from the package manual. PNG and JPEG follow SVG.
Known differences from the canvas and SVG: Quantikz puts the Arrow tip on the destination's centre line, whereas the canvas and SVG stop the tip at the near rail's outer edge. Quantikz cannot render the Join gap in the destination's near rail, so Quantikz exports Join as a plain classical connector ending on the destination.

Persistence (`src/project_file.rs`): store `result_wire` in a new project version 9, keep versions 1–8 readable, and validate it (measurement-only, in range, different from the measured wire, no overlap).

Leave for later tasks: conditional operations, multiple destinations per measurement, resets, and ending measured wires (#51).

## Acceptance criteria

- [ ] A measurement's result can be sent to another wire above or below, shown as a double-line connector. Each routed measurement has a connector end: an arrowhead centred between the rails (default) or a join, where the rails merge into the destination's double rails with its near rail opened between them. The destination must be classical in its column, from its label or an earlier meter.
- [ ] Choosing an occupied or out-of-range destination is rejected with no change. Selecting the connector selects the measurement.
- [ ] Deleting the measurement, undo and redo, and save then reopen all preserve or restore the routing correctly. A resize that would hide a result wire is refused.
- [ ] SVG and Quantikz output include the connector. Existing circuits and version 1–8 projects render and export unchanged.

## Verification

Run in this worktree: `cargo test --locked`, `cargo check --locked`, `git diff --check`. Add tests for span and overlap, rejection, deletion, resize, undo and redo, project round trip and version validation, SVG geometry, and Quantikz text. Compile a representative Quantikz example if a LaTeX install is available, and record any native editor check that was not performed.

## Risks and implementation notes

Many call sites read `span()` or `operands()`; keep `operands()` as the measured wire only so existing exports still work. Keep the connector style separate from the wire label. Do not change row pitch or shift existing gates.
