# Task 017 — Separate the circuit document from editor state

## Goal and context

Provide a circuit model that can be edited and tested without creating a GPUI window and can later serve the canvas and exporters. [Issue 17](https://github.com/AdamSmith-physics/QCDesigner/issues/17)

## Scope

Keep dimensions, figure settings, stable gate IDs, typed operations, column, ordered operand wires, and label text and format in the document. Keep selection, last-click tracking, and compiled label entities in the editor. Wire existing UI entry points to the new model.

## Acceptance criteria

- Document placement, lookup, removal, and validation work with ordinary Rust values. Invalid placement is atomic. Preserve operand order separately from any display span.
- The existing generic gate, selection, plain and LaTeX label editing, cached rendering, and figure settings continue working. Removing a gate clears any stale selection and cache entry.
- Preserve observable valid editor interactions. Palette behavior, CNOT UI, SVG export, and serialization belong to later issues.

## Verification

Run cargo test, cargo check, and git diff --check. Add focused window-free tests for placement, identity, lookup, removal, operand validation, and rejected changes. Check the editor integration through its normal entry points where feasible and report any unverified interaction.

## Risks and implementation notes

Inspect existing model and UI call sites. Avoid recompiling math labels on each frame, duplicating authoritative data, or accepting invalid dimensions that orphan gates.
