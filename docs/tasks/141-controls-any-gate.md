# Task 141 — Quantum controls on any gate

Issue: #141. Stacked on task 137 (conditions on any gate).

## Goal and context

Only a NOT can have any number of controls; a CZ and a controlled phase have two wires. Users need controlled-U, controlled-H, controlled rotations, Fredkin, and CZ or phase gates with several controls, as in phase estimation and the Hadamard test.

## Scope

- **Gates:** zero or more added controls, each filled or open, on single-qubit gates, blocks, SWAP in both styles, RXX, RYY, RZZ, CZ and controlled phase. CNOT and legacy Toffoli keep their present behaviour. Measurements and Resets take no controls.
- **Panel:** a Controls section with a wire picker in the manner of the CNOT one, and the existing open/filled switch per control. It is easy to find for a plain single-qubit gate. Unavailable wires give a reason.
- **Rules:** controls differ from operands and from each other, and are on live quantum wires. Occupancy uses the full span with controls and any classical condition. Every edit (operands, controls, style, wires, rows) is one undo step and leaves a valid circuit or is refused with a reason. Copy, cut, paste, duplicate, row changes, selection, marquee and hit-testing cover controls.
- **Drawing, control outside the gate's shape:** a line runs from the nearest edge of the box, cross, crossing strand or dot, through other controls, to the dot or ring. It never shows inside a box or ring. It matches the existing CNOT and controlled phase look.
- **Drawing, control between the gate's wires:** allowed on a joining line (cross SWAP, CZ, controlled phase). A box covering the control's wire, or a crossing SWAP, is refused with a reason. This follows the rules of task 137 for conditions.
- **With a condition:** controls and a classical condition can be combined, on the same or opposite sides, without rails and line being confused.
- **Outputs:** canvas, SVG, PDF, PNG, JPEG and TikZ agree, including transparent backgrounds.
- **Quantikz:** `\ctrl`/`\octrl` chains to the gate, or a clear refusal where the format cannot draw it.
- **OpenQASM:** `ctrl @`/`negctrl @` with counts, or a standard name where one exists (`ch`, `crx`, `cry`, `crz`, `cswap`, `cp`). RXX, RYY and RZZ stay as they are now if they are unsupported.
- **Qiskit:** standard methods where they exist, otherwise `Gate.control(n, ctrl_state=...)`. Mind the bit order of `ctrl_state`. Custom boxes stay refused as today.
- **Import:** all three formats accept these gates instead of refusing or boxing them. Known names (`ch`, `cswap`, `ccz`, `crx`, `cu` and similar) become the drawn controlled gate where the meaning is exact. A controlled S or Rz keeps its exact meaning.
- **Project file:** version 16. Controls on these gates are accepted only from version 16. Older files load unchanged.
- **App version:** 0.5.0 in `Cargo.toml` and the QCDesigner entry of `Cargo.lock`.

### Not in scope

Controls on measurements or Resets, turning a CNOT into a controlled X box, `pow`.

## Acceptance criteria

- [ ] Each listed gate can be given one and several controls, filled and open, above, below and (where drawable) between its wires.
- [ ] Rendered figures were inspected for each gate type and control position, with and without a condition.
- [ ] Exported Qiskit scripts and OpenQASM give the right unitary for mixed open and filled controls; imports of all three formats round-trip.
- [ ] No sequence of random edits gives an invalid or overlapping circuit, and undo is exact.
- [ ] Output for existing circuits is unchanged apart from the project version.

## Verification

- `cargo +1.100.1 test --release --locked < /dev/null`
- `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown < /dev/null`
- Unitary comparison against Qiskit.
- Manual: add controls to each gate type in the app and export in every format.

## Implementation notes

`Gate::control_wires` returns a prefix of `operands` today. A separate list of added controls, with `control_wires` covering both, is likely simpler than mixing them into `operands`, since much code reads operands as the gate's own wires. Audit every use of `operands()` and `span()`. `layout::condition_connector` already finds the outer edge of each shape and is worth sharing.

### Decisions

- **Model.** A gate keeps added controls in their own sorted list. `Gate::span` covers the whole gate; `Gate::body_span` covers its own shape.
- **Never a silent change.** Moving an operand onto a control's wire is refused. So is any change that would put a control behind a box or between the wires of a crossing SWAP. A single control moved to another wire keeps its open state, as the CNOT picker's single selection does.
- **Conditions.** Rails start at the outermost added control when the condition is beyond it. A condition between the gate and a control puts its dot on the control line, so rails and line never run side by side.
- **Controlled phase with added controls.** Qiskit: `mcp`. OpenQASM: `cp` under modifiers when the gate's own control is filled, else `p` with every control as a modifier.
- **CZ with added controls.** It is written as Z on one filled dot, controlled by the others. With every dot open, that target is flipped before and after.
- **RXX, RYY, RZZ, uncontrolled phase.** OpenQASM refuses controlled rotations of this kind as it refused the plain ones.
- **Quantikz.** A controlled single-qubit box is written `\gate[1]{..}`, which tells our importer it is not a controlled phase's `\gate{..}`. In other sources, a controlled `\gate` labelled X or Z is a CNOT or CZ, a bare angle is a controlled phase, and any other label is a controlled box.
- **`cu`.** It is read as a controlled U box only when its fourth angle is zero; otherwise it stays a labelled box.
- **Phase of a source's definitions.** A definition may match a library's up to a global phase, which a modifier would make visible. Each library entry says whether it is exact, and a definition is exact only if its entry is and so is everything it calls. `ctrl`, `negctrl` and `inv` on any other name the source defines are refused; without a modifier it is read as before.
- **Modifiers and libraries.** OpenQASM 2 files take no modifiers. After `include "qelib1.inc"`, with or without `stdgates.inc`, modifiers on `rz`, `sx`, `sxdg`, `ch`, `rxx` and `rzz` are refused, and so is one on a source gate calling any of them: that file defines them only up to a global phase (checked against Qiskit 2.6.3's copy, taking its `U` as Qiskit does).
- **Comparing definitions.** Every Qiskit-defined name that is drawn as a gate, not a labelled box, is compared with Qiskit's body before the standard gate is used. A body that calls a gate the source redefined is the source's own.
- **Control directions.** The quantikz chain is found by a search that grows polynomially with the controls, with the same result as trying every assignment.
- **Symbolic angles.** A controlled quantikz `\gate` labelled with a symbolic angle is read as a box of that name, with a note.
- **Project files.** Version 16 adds `controls`, a list of wires.

### Known limitations

- Which of a CZ's or controlled phase's dots is "its own" is not kept by any exchange format; the drawing and the unitary are the same.
- Code formats have no controlled box, so a controlled X or Z box exported as `cx` or `cz` comes back as a CNOT or CZ.
- Quantikz draws a crossing SWAP as crosses, as before, and RXX, RYY and RZZ come back from it as labelled boxes, as before.
- Controlled custom boxes, controlled √X and controlled U cannot be exported to Qiskit or OpenQASM, like their uncontrolled forms.
- Qiskit's OpenQASM 2 `mcphase` definition is still read as the source's own box.
- Control wires cannot be picked on the canvas; use the panel.
