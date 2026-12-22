# Task 137 — Classical conditions on any gate

Issue: #137. Stacked on task 135 (import), which is stacked on task 136 (open controls).

## Goal and context

A gate can act only when a measured bit has a given value, but only single-qubit gates offer this. Users want it for every gate.

## Scope

- **Gates:** single-qubit, two-qubit and multi-qubit blocks, CNOT with any controls and targets, legacy Toffoli, CZ, SWAP in both styles, controlled phase, RXX, RYY, RZZ. Measurements and Resets are operations rather than gates and stay unconditioned.
- **Settings panel:** the existing condition source, open/filled switch and connector label appear for all of these, with the same behaviour.
- **Rules:** occupancy uses the full span including the classical wire. Changing operands, sources, routes, wires or rows keeps the document valid or refuses with a reason, as it does now for single-qubit gates. Undo, copy, cut, paste, duplicate, selection and hit-testing all cover the wider gate.
- **Drawing, classical wire outside the gate's wires:** double rails run from the nearest edge of the gate's drawn shape (box, target circle, control dot or ring, cross, crossing point) to the condition dot or ring. They must not show inside a target circle or ring, or cover another part of the gate.
- **Drawing, classical wire between the gate's wires:** where the gate is joined by a vertical line, the dot or ring sits on that line at the classical wire. Where a box would cover the classical wire, refuse with a clear reason in the panel. Make sure a condition dot cannot be mistaken for a quantum control; it lies on a double classical wire.
- **Figures:** canvas, SVG, PDF, PNG, JPEG and TikZ agree, on transparent backgrounds too.
- **Quantikz:** exported faithfully, or refused with a clear reason where the format cannot draw it.
- **OpenQASM and Qiskit:** one conditional block around all statements of the gate, including multi-target CNOT and the three-statement CZ with both ends open.
- **Import:** conditions on these gates are accepted from OpenQASM, Qiskit and Quantikz instead of refused. A conditional block with several statements conditions each gate.
- **Project file:** version 15. A condition on a gate other than single-qubit is accepted only from version 15. Older files are unaffected.
- **App version:** 0.4.0 in `Cargo.toml` and the QCDesigner entry of `Cargo.lock`.

### Not in scope

Conditions on several bits or on register values, conditioned Resets and measurements, controls on custom blocks, moving the Quantikz connector label.

## Acceptance criteria

- [ ] Every gate type listed can be conditioned from the panel, open or filled, with the classical wire above, below and (where drawable) between its wires.
- [ ] Every edit is one undo step, and no edit leaves an invalid or overlapping circuit.
- [ ] Rendered figures were inspected for each gate type and position.
- [ ] Generated Qiskit scripts build, with the right gates inside each condition and the right value; imports of all three formats round-trip.
- [ ] Output for existing circuits is unchanged, apart from the project version.

## Verification

- `cargo +1.100.1 test --release --locked < /dev/null`
- `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown < /dev/null`
- Manual: condition each gate type in the app and export in every format.

## Implementation notes

Design:

- `GateType::can_be_conditioned` is the single test for which gates qualify: all but Measurement and Reset.
- A classical wire outside the gate's span gets rails from the nearest end. A wire between the gate's wires needs a joining line: CNOT, CZ, controlled phase and cross-style SWAP have one; boxes (single- and multi-qubit, Toffoli, RXX, RYY, RZZ) and crossing-style SWAP do not and are refused.
- The refusal holds in both orders of edits: setting a condition, changing a block's wires, and changing SWAP style. The panel says why a classical wire is unavailable.
- `layout::condition_connector` computes the connector for all outputs. Rails stop at a box edge, at the outline of a target circle or open ring, at the dot, within the arms of a cross, or on the outer strand of a crossing. Between the wires there are no rails; an open ring cuts the gate's own line (`layout::condition_cut`).
- Quantikz: outside the span, `\ctrl[vertical wire=c]{n}` or `\octrl` to the nearest end; between, a bare `\control{}` or `\ocontrol{}` on the classical wire. Import attaches such a bare dot to the gate in that column whose wires lie on both sides of it.
- OpenQASM and Qiskit exporters already wrapped all statements of a gate in one block and needed no change.

Known limitations:

- A conditioned gate that imports as several gates does not keep one block: a multi-target CNOT returns as one CNOT per target, and a CZ with both ends open as `x`, CZ, `x`, each conditioned.
- Quantikz still cannot draw boxes over non-consecutive wires, Toffoli, or some multi-control CNOTs, with or without a condition. A crossing SWAP is exported as crosses. The connector label can overlap the classical wire, as before.
- Quantikz import does not accept a `\wire` link that ends on a bare dot of a multi-wire gate; the exporter does not write that form.
- Quantikz import reads a `\wire` reaching any row of a `\gate[n]`, and a `\ctrl` chain that passes through a classical wire to a gate on the other side. A quantum control or swap that stops at a classical wire is refused.
