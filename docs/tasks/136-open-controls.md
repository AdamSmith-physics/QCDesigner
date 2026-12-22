# Task 136 — Open (negative) controls and classical conditions

Issue: #136

## Goal and context

Every control is a filled dot, meaning "acts when the qubit is 1". Circuit figures often need an open control: a hollow dot meaning "acts when the qubit is 0". Task 135 (import) refuses open controls until the editor has them, and will add them after this lands.

## Scope

- **Model:** each control of a CNOT (any number, and the legacy Toffoli) and the control of a controlled phase can be open or filled; either end of a CZ can be open. Filled stays the default. Changes go through the undo history, one step each. The state follows the control when its wire is changed, survives copy, cut, paste, duplicate and row changes, and is dropped when a control becomes a target or is removed.
- **Classical conditions:** a gate conditioned on a routed measurement can be open (acts when the bit is 0); filled stays the default. It belongs to the gate, so gates sharing a measurement can differ. One undo step per change. Survives copy, cut, paste and duplicate when the condition does, is cleared whenever the condition is removed or dropped, and is kept when the source changes. The settings panel shows a filled/open switch beside the condition source, only when a condition is set. The condition dot becomes a ring of the same outer size with neither the classical rails nor the connector inside it, in every figure output, without colliding with the connector label on the canvas, SVG, raster, PDF and TikZ outputs (Quantikz is the exception, below). Quantikz uses the open form of the condition dot; OpenQASM 3 `if (!c[j])`; Qiskit `if_test((qc.clbits[j], 0))`. Output for filled conditions does not change. Project version 14 field, only on gates with a condition source.
- **App version:** 0.2.0 (Cargo.toml and the QCDesigner entry in Cargo.lock only). Separate from the project format version.
- **Settings panel:** a compact way to switch each control between filled and open, labelled by wire, for all the gates above, usable by keyboard. Follow the existing panel components.
- **Drawing:** a ring of the same outer size as the filled dot, with the line thickness setting. Neither the wire nor the connector shows inside it. The canvas, SVG, PDF, PNG, JPEG and TikZ outputs agree. Do not paint a white disc if the figure background can be transparent: follow how the project already hides lines, or stop the lines at the ring. Check dark theme, zoom, pixel snapping and thick lines.
- **Quantikz:** `\octrl` / `\ocontrol`.
- **OpenQASM 3:** `negctrl @`, mixed with `ctrl @` as needed. Output for circuits without open controls does not change.
- **Qiskit:** `ctrl_state`, with its bit order checked in real Qiskit. Output for circuits without open controls does not change.
- **CZ semantics:** an open end means that qubit's 0 state takes the role of 1. With both ends open the phase falls on 00, which is not `negctrl @ z`; export something correct.
- **Project file:** version 14. Older files load with filled controls. Validate the field: only on gates that have controls, only on their control wires, no repeats, and only from version 14.

### Not in scope

Controls on custom blocks, import, conditions on gates other than single-qubit ones (the model has none).

## Acceptance criteria

- [ ] Any mix of open and filled controls can be set, undone, saved, reloaded, copied and pasted.
- [ ] Nothing shows inside the ring on screen or in any figure export, including on a transparent background.
- [ ] Every code export is correct for one open control, mixed multi-controls, multi-target CNOT, CZ with one and both ends open, and controlled phase.
- [ ] Existing golden files and exports without open controls are unchanged, apart from the project version.
- [ ] Malformed or out-of-version open-control data is rejected with a clear error.
- [ ] Open conditions can be set, undone, saved, reloaded and copied; two gates on one measurement can have opposite conditions; all figure and code outputs show them.
- [ ] The app version is 0.2.0 and `--locked` still passes.

## Verification

- `cargo +1.100.1 test --release --locked < /dev/null`
- `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown < /dev/null`
- Compare the unitaries of the generated Qiskit scripts with the intended matrices, using the Qiskit virtual environment supplied by the orchestrator.
- Manual: set open controls on each gate type, export in every format, inspect.

## Risks and implementation notes

- Qiskit's `ctrl_state` integer is little-endian in the control list.
- Task 135 is being built in parallel and touches `root_view.rs`, `app.rs` and new files. Avoid unrelated edits there.

### Design decisions

- A gate stores its open controls as a sorted list of wires, and `condition_open`. When operands change, a two-wire gate's state follows the end (so picking the other end's wire moves it); a CNOT's stays with its wire and follows a control that moves to another wire.
- A ring has the filled dot's outer radius. Its stroke is the line thickness, capped at half the radius so that a hole always remains (at default size this caps thicknesses above 2.4).
- Nothing is painted inside a ring. Wires, classical rails, the connector and the condition's rails are stopped at it (`layout::ring_reach`), so transparent and coloured backgrounds show through. The canvas draws the control ring as a path and the condition ring as a border-only element.
- Settings: one switch per control, labelled "Wire n" under "Open controls (act on 0)", and an "Open (acts on 0)" switch under the condition source.
- OpenQASM 3: an open condition is `if (!c[j])`, mirroring the existing `if (c[j])` (a bit converts to bool). CNOT uses `negctrl @`/`ctrl @` runs in operand order. CZ with one open end is `negctrl @ z open, filled`; with both, `x b; negctrl @ z a, b; x b` (a controlled `gphase` is equivalent but less widely supported).
- Qiskit: `ctrl_state`, written `0` for a single control and otherwise as a binary literal whose rightmost digit is the first control.
- Project format 14 adds `open_controls` and `condition_open`; either is rejected on a gate that cannot carry it, or in an older version.

### Known limitations

- Only single-qubit gates can be conditioned, and they have no quantum controls, so one gate cannot have both an open control and an open condition.
- The legacy Toffoli cannot be loaded or placed, and is drawn as a box; the model, settings panel and code exporters handle its controls, but it has no dots to draw.
- At very small gate sizes or very thick lines a ring's hole is small, as filled dots are already hard to see there.
- In Quantikz the connector label sits on the classical wire and can touch the condition ring. The placement is the same as for filled conditions and the label output is unchanged here; fixing it is a separate follow-up.
- The OpenQASM exporter refuses controlled phase gates, open or not, so the code-export acceptance criterion for controlled phase does not apply to OpenQASM.
- Qiskit's OpenQASM 3 loader needs `qiskit_qasm3_import`, which is not installed, so the QASM output was checked with a small independent evaluator of the exported gate statements. Qiskit's `BasicSimulator` cannot run `if_test`; the condition values were checked in the built circuit.
- The canvas and settings panel were only drawn headlessly; they need a manual look.

