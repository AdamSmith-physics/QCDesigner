# Task 068 — Condition a single-qubit gate on a measurement result

## Goal and context

Build the first measurement feedback circuit described in roadmap item 14. A user can add a condition to a single-qubit gate using a measurement that already routes its result to a classical wire. The gate runs when that bit equals 1. [Issue #68](https://github.com/AdamSmith-physics/QCDesigner/issues/68)

## Scope

Add an optional condition to the existing single-qubit gate and an inspector control to choose or clear its source. Show the classical control on the canvas, SVG and Quantikz. Allow several measurement and condition connectors on the same classical wire. Add optional plain-text labels beside the measurement result endpoint and classical control dot. Persist the choices and labels in editable projects and use the existing document history for edits. Measurement termination, reset, multi-bit conditions, testing for 0 and conditions on other gate kinds are future work.

## Acceptance criteria

- [ ] The single-qubit gate inspector offers an unconditional option and names the classical destination. When several eligible sources use that wire, identify each by its label or measurement location, with unambiguous choices even if labels repeat. Selecting, clearing, undoing and redoing the condition updates the diagram and inspector together.
- [ ] Every earlier measurement that explicitly routes to the classical wire can be chosen, including one followed by another measurement routed to the same wire. Multiple measurements and conditions can share a wire in different columns. Adding another route leaves an existing condition attached to the chosen source.
- [ ] Preserve ordinary per-column span collision checks. Removing a measurement with a dependent condition or changing its destination remains guarded so existing connections stay valid. Clearing the condition allows these edits.
- [ ] The measurement and single-qubit gate inspectors accept optional single-line plain-text labels for their result endpoint and control dot respectively. Blank labels leave the existing symbol alone. Labels appear near the endpoint on the canvas, in SVG and in Quantikz. The canvas connector still selects the corresponding gate. Raster and PDF inherit the labels through SVG.
- [ ] Save, reopen, undo and redo preserve the optional labels and selected source, even when runtime IDs are recreated. Existing projects retain their current appearance and settings, and malformed references are rejected with a useful error.
- [ ] Showing a connector label preserves the configured gate size across the full range. Labels reserve layout space independently and remain inside the canvas and SVG viewport, including above the first wire and at small gate sizes.
- [ ] The measurement meter uses a joined outline at every size on both the canvas and SVG, with no seam between its arc and baseline.
- [ ] Update the roadmap when the milestone is delivered.

## Verification

Run the full suite with `cargo test --locked --offline < /dev/null` and check `git diff --check main...HEAD`. Add targeted regression coverage for feedback source validation, multiple measurement sources on one wire, protected references, label undo/redo, file round-trip, invalid persisted references, and labeled export geometry or output where existing tests cannot catch the new behavior. Exercise a labeled routed measurement and a labeled conditioned gate in the compiled Quantikz fixture with pdfLaTeX available. Where the desktop can be exercised, set and clear a condition from the inspector, click its control, reopen the project, and compare the canvas with exported SVG.

## Risks and implementation notes

Save files recreate gate IDs. Use the existing persistence model to resolve a saved source after gates and routes have been loaded. Account for both old and new spans during an edit, and keep a classical result separate from the conditioned gate's quantum operand. Reuse existing document validation, layout and export helpers where they fit.
