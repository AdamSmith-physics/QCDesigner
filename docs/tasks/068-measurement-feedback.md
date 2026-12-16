# Task 068 — Condition a single-qubit gate on a measurement result

## Goal and context

Build the first measurement feedback circuit described in roadmap item 14. A user can add a condition to a single-qubit gate using a measurement that already routes its result to a classical wire. The gate runs when that bit equals 1. [Issue #68](https://github.com/AdamSmith-physics/QCDesigner/issues/68)

## Scope

Add an optional condition to the existing single-qubit gate and an inspector control to choose or clear its source. Show the classical control on the canvas, SVG and Quantikz. Persist it in editable projects and use the existing document history for edits. Measurement termination, reset, multi-bit conditions, testing for 0 and conditions on other gate kinds are future work.

## Acceptance criteria

- [ ] The single-qubit gate inspector offers an unconditional option and identifies eligible measurements by wire and column. The condition explicitly says the gate runs when the result is 1. Selecting, clearing, undoing and redoing the condition updates the diagram and inspector together.
- [ ] An eligible source is an earlier measurement with an explicit classical result destination. The condition identifies the source measurement, and the result on the destination must still belong to that measurement when the gate runs. An intervening write to that same wire makes the older measurement ineligible. No dangling or ambiguous condition can be loaded or created.
- [ ] The condition reserves the span between the classical destination and the gate in the gate's column. A conflicting gate or operand edit is refused atomically. Removing or rerouting a measurement with a dependent gate, or rerouting another measurement so it would overwrite a used result, is refused with a reason. Clear the condition to allow those edits. Keep unrelated editing supported.
- [ ] The canvas and SVG show a filled control dot on the result wire and a classical connector to the controlled gate, above or below as needed. Clicking the connector selects the gate. Raster and PDF use the existing SVG export path. Quantikz shows the same classical control and compiles.
- [ ] Save and reopen preserves the source reference and condition, even when runtime gate IDs are recreated. Older project files load with unconditional gates. Malformed project references are rejected with a useful error.
- [ ] Update the roadmap when the milestone is delivered.

## Verification

Run the full suite with `cargo test --locked --offline < /dev/null` and check `git diff --check main...HEAD`. Add targeted regression coverage for feedback source validation, blocked edits, undo/redo, file round-trip, invalid persisted references, and export geometry or output where existing tests cannot catch the new behavior. Exercise a routed measurement and a later conditioned gate in the compiled Quantikz fixture with pdfLaTeX available. Where the desktop can be exercised, set and clear a condition from the inspector, click its control, reopen the project, and compare the canvas with exported SVG.

## Risks and implementation notes

Save files recreate gate IDs. Use the existing persistence model to resolve a saved source after gates and routes have been loaded. Account for both old and new spans during an edit, and keep a classical result separate from the conditioned gate's quantum operand. Reuse existing document validation, layout and export helpers where they fit.
