# Task 128 — Organise the gate palette into groups

## Goal and context

Issue #128. `src/views/gate_selector_view.rs` renders the Gate Palette as a few wrapping rows of gate buttons (`FIXED_PRESETS`, `MEASUREMENT_PRESET`, `RESET_PRESET`, rotation and custom entries, etc.) with a hint line. The user wants it organised before production.

## Scope

- Group the entries under small, quiet section headings, in this order (adapt to the entries that actually exist; do not invent gates): **Single-qubit** (I, X, Y, Z, H, S, S†, T, T†, U), **Rotations** (Rx, Ry, Rz, phase, etc.), **Multi-qubit** (CNOT, CZ, SWAP, Toffoli/controlled, etc. as present), **Measure and reset**, **Custom** (user-defined/label gates). Keep the zoom controls in the tab bar suffix untouched (they were just moved there in task 107).
- Add a short tooltip per gate with its name (and matrix or one-line description where it already exists as data). Keep existing click-to-pending-then-place behaviour, enabled/disabled logic and hint text unchanged.
- Groups wrap and scroll like today; headings should be compact (small muted text) so the palette does not grow much taller. Optionally make groups collapsible only if trivial and tested; default expanded.

## Acceptance criteria

- [ ] Palette entries appear under the group headings, none lost or duplicated (add a test that every preset appears exactly once).
- [ ] Gate selection/placement works as before; disabled states unchanged.
- [ ] `cargo +1.100.1 test --release --locked` and the wasm check pass.

## Verification

Cargo with `--locked` and `< /dev/null`. Say plainly what you could not verify visually.

## Risks and implementation notes

Other tasks in flight: 127 (panel widths in `root_view.rs`/`dimensions.rs`), 129 (copy/paste), 130 (fit-to-window: it will add a button to the zoom controls that live in this file's `zoom_controls()`; do not restructure that function).
