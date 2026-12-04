# Task 045 — Add labeled general multi-qubit blocks

## Goal and context

Draw custom operations on any set of two or more connected wires using the spanning box visual language from task 043. [Issue 45](https://github.com/AdamSmith-physics/QCDesigner/issues/45)

## Scope

Add a Block palette entry, the existing MultiQubit operation, a compact wire picker, label and connection style editing, canvas and SVG, and project persistence. Finish roadmap row 10 and identify wire labels and initial states as next.

## Acceptance criteria

- Place on the marked wire and nearest free adjacent wire, preferring below. Explain disabled placement in a tooltip. Select the new gate with an editable U label and the existing plain text and LaTeX controls.
- Use numbered multi-select wire buttons. Require two or more distinct connected wires and reserve the full span from the first to the last. Allow skipped wires. Block span conflicts and keep the prior gate on failure. Each valid change is one undo step with stable gate identity. Keep the picker usable in narrow inspectors and avoid full per-wire validation on render.
- Reuse the interaction rotation box and both connection styles. Default to Wire breaks. Connection markers show connected wires; SVG gaps are transparent. Match canvas and SVG geometry. Keep rotations fixed at two wires.
- Use project version 6 for blocks; open older versions 1–5 and keep their behavior. Reject blocks tagged with older versions. Round-trip connected wires, labels, LaTeX and style. Retain the established version policy.

## Verification

Run cargo test --locked, cargo check --locked, and git diff --check. Cover placement and disabled placement, expanding and shrinking a span with skipped wires, rejecting overlap/minimum count, history, both connection styles, export and version tests. Include a case with an unconnected wire below the first circuit row. Check the native editor if feasible and note remaining manual checks.

## Risks and implementation notes

Preserve the model validator as the authority. Existing shared box geometry already distinguishes operands from span. Use a shared predicate for operations with connection styles and keep the existing pair picker separate from the block picker. Hold the gate-ID lock in tests that allocate IDs.

## Visual follow-up

- Center the palette icon inside the button's content area. Shorten the wire stubs and leave clear space at all button edges.
- Size spanning-box columns from the visible gate box, like single-qubit gates. Draw wire breaks outside the box without adding layout width. Keep breaks on the wire layer so adjacent boxes or symbols remain intact. Canvas and SVG should produce equivalent gaps, including with thick lines, tight spacing, and neighboring gates.
- Confirm that adding a Block with the same visible width as a single-qubit gate leaves neighboring column centers in place. Verify both styles and note any native UI checks that could not be run.

## Minimum spacing follow-up

- Require at least 6 logical pixels for edited column spacing; continue reading and preserving legacy values from 1 to 5. Increasing a legacy value steps to 6; decreasing it leaves it unchanged.
- Limit each exterior break to one third of the free wire to its neighbor or diagram end, preserving a visible segment even when breaks face each other. Verify opposing breaks, end stubs, legacy project round trips and spacing controls.
