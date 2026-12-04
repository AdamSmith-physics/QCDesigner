# Task 047 — Add wire labels and initial-state notation

## Goal and context

Let users annotate individual wires in circuit figures with names or initial states. [Issue 47](https://github.com/AdamSmith-physics/QCDesigner/issues/47)

## Scope

Add one optional label per wire with plain-text and LaTeX modes. Edit labels from a numbered wire editor in Circuit Settings. Render them on the left in the canvas and SVG. Include undo/redo and editable project persistence.

## Acceptance criteria

- A user can choose a numbered wire, edit or clear its label, and switch between plain text and LaTeX. Initial states such as |0⟩ are display labels. Use the existing text edit conventions and keep a single committed edit per undo step. Settings remain usable at narrow widths and update after undo, redo and opening a project.
- Right-align labels in a shared left gutter and vertically center each on its wire. Use measured widths and a consistent gap before the wire starts. The widest label reserves space without shifting the relative gate positions or changing cropping of unused columns. Unlabeled circuits keep existing geometry. Labels appear in SVG with the same alignment and spacing, including on circuits with no gates.
- Increasing wire count adds unlabeled wires. Shrinking retains surviving labels and rejects removal of a labeled wire with an explanation until it is cleared. Existing gate resize validation stays in force.
- Persist labels and formats in project version 7. Older projects open with unlabeled wires and retain their existing geometry. Validate wire indices or label counts during load. Reuse the compiled math cache and SVG label machinery where possible.

## Verification

Run cargo test --locked, cargo check --locked, and git diff --check. Cover mixed plain and math labels, empty and wide labels, alignment and crop with sparse gates, wire count changes, history, version compatibility and project reload. Compare a labeled circuit in the live editor and SVG where feasible, and record any unverified native interactions.

## Risks and implementation notes

Use measured metadata to keep canvas and SVG aligned. Keep UI caches outside the document and avoid compiling the same LaTeX every frame. Avoid stale labels on project load or history replay. Update the roadmap to identify measurement and classical wires as next.
