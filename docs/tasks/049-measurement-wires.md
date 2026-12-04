# Task 049 — Add measurement gates and classical wires

## Goal and context

Let users draw measurement and classical outputs in editable circuit figures. [Issue 49](https://github.com/AdamSmith-physics/QCDesigner/issues/49)

## Scope

Add a one-wire Measurement gate, a per-gate classical output option, and a per-wire setting for classical style from the start. Apply the shared wire and symbol geometry in the canvas and SVG. Include history and project persistence. Measurement results, conditional operations, and feedback are a later task.

## Acceptance criteria

- The Measurement palette entry places on the marked cell, draws a meter, and opens Gate Settings. Classical output defaults on and can be turned off. The quantum wire stays single up to the meter. Double lines start at the meter's right edge and extend to the end.
- Circuit Settings lets users mark each wire classical from the start. A whole classical wire is double from its left endpoint. On a quantum wire with multiple measurements, the first measurement with classical output enabled starts the double segment. Turning its option off or deleting it recalculates from the next enabled measurement. These settings describe the figure.
- Use consistent, visible double-line spacing at supported stroke widths. Respect existing wire breaks, gate positions, labels, and export crop. Share geometry where possible so screenshot and export show the same transitions. Existing projects display single wires until edited.
- Gate placement, deletion, and both style edits support undo and redo. Resize retains surviving wire settings. Persist measurement and wire styles in version 8, keep versions 1–7 readable, and validate the new fields.

## Verification

Run cargo test --locked, cargo check --locked, and git diff --check. Cover a middle and final-column measurement, the classical-output toggle, two measurements on one wire, whole classical wires, wire breaks, export, history, and old/new project round trips. Check the native editor and SVG at minimum and maximum line thickness if feasible, and record any unverified native checks.

## Risks and implementation notes

Keep style separate from wire label contents. Use actual canvas bounds for transition positions when labels widen a column, and preserve the cropped SVG wire lead. Avoid changing the row pitch or shifting existing gates. Update the roadmap to identify Quantikz export as next.
