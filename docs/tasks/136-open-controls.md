# Task 136 — Open (negative) controls

Issue: #136

## Goal and context

Every control is a filled dot, meaning "acts when the qubit is 1". Circuit figures often need an open control: a hollow dot meaning "acts when the qubit is 0". Task 135 (import) refuses open controls until the editor has them, and will add them after this lands.

## Scope

- **Model:** each control of a CNOT (any number, and the legacy Toffoli) and the control of a controlled phase can be open or filled; either end of a CZ can be open. Filled stays the default. Changes go through the undo history, one step each. The state follows the control when its wire is changed, survives copy, cut, paste, duplicate and row changes, and is dropped when a control becomes a target or is removed.
- **Settings panel:** a compact way to switch each control between filled and open, labelled by wire, for all the gates above, usable by keyboard. Follow the existing panel components.
- **Drawing:** a ring of the same outer size as the filled dot, with the line thickness setting. Neither the wire nor the connector shows inside it. The canvas, SVG, PDF, PNG, JPEG and TikZ outputs agree. Do not paint a white disc if the figure background can be transparent: follow how the project already hides lines, or stop the lines at the ring. Check dark theme, zoom, pixel snapping and thick lines.
- **Quantikz:** `\octrl` / `\ocontrol`.
- **OpenQASM 3:** `negctrl @`, mixed with `ctrl @` as needed. Output for circuits without open controls does not change.
- **Qiskit:** `ctrl_state`, with its bit order checked in real Qiskit. Output for circuits without open controls does not change.
- **CZ semantics:** an open end means that qubit's 0 state takes the role of 1. With both ends open the phase falls on 00, which is not `negctrl @ z`; export something correct.
- **Project file:** version 14. Older files load with filled controls. Validate the field: only on gates that have controls, only on their control wires, no repeats, and only from version 14.

### Not in scope

Open classical conditions (acting when a measured bit is 0), controls on custom blocks, import.

## Acceptance criteria

- [ ] Any mix of open and filled controls can be set, undone, saved, reloaded, copied and pasted.
- [ ] Nothing shows inside the ring on screen or in any figure export, including on a transparent background.
- [ ] Every code export is correct for one open control, mixed multi-controls, multi-target CNOT, CZ with one and both ends open, and controlled phase.
- [ ] Existing golden files and exports without open controls are unchanged, apart from the project version.
- [ ] Malformed or out-of-version open-control data is rejected with a clear error.

## Verification

- `cargo +1.100.1 test --release --locked < /dev/null`
- `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown < /dev/null`
- Compare the unitaries of the generated Qiskit scripts with the intended matrices, using the Qiskit virtual environment supplied by the orchestrator.
- Manual: set open controls on each gate type, export in every format, inspect.

## Risks and implementation notes

- Qiskit's `ctrl_state` integer is little-endian in the control list.
- Task 135 is being built in parallel and touches `root_view.rs`, `app.rs` and new files. Avoid unrelated edits there.
