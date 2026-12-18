# Task 101 — Qiskit Python export

## Goal and context

Add a Qiskit Python script export beside OpenQASM 3 and Quantikz, for users who want to run the circuit. Model it on `src/qasm_export.rs` (task 085). [Issue #101](https://github.com/AdamSmith-physics/QCDesigner/issues/101)

## Scope

- New `src/qiskit_export.rs` producing a script: `from qiskit import QuantumCircuit`, register sizes matching quantum/classical wires, gates mapped to `QuantumCircuit` methods (h, x, y, z, s, sdg, t, tdg, rx/ry/rz with numeric angles parsed like the QASM exporter, cx, cz, swap, ccx/mcx, cp, rxx/ryy/rzz, measure, reset, classically conditioned gates via `with qc.if_test((creg, 1)):`). Unsupported operations return the same style of specific error as the QASM export.
- Add "Qiskit (Python)" to the title bar Export menu, handled in the same way as OpenQASM (native save dialog and web download; `.py`, text MIME). Reuse the existing figure-export plumbing; keep the web path working.
- Golden-file test for the Bell circuit and tests for each mapped gate and each error. If Python with qiskit is available locally, optionally check that a generated script runs; do not require it in CI.
- Update `docs/ROADMAP.md` (Qiskit done).

## Acceptance criteria

- [ ] Exporting the Bell circuit gives a correct script (golden test).
- [ ] Unsupported operations are reported by name.
- [ ] Menu item works on native; wasm check passes.
- [ ] `cargo +1.100.1 test --release --locked` passes; `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown` passes.

## Verification

Run cargo with `--locked` and `< /dev/null`.

## Risks and implementation notes

Another task edits `src/project_file.rs` and `file_names.rs`; avoid those. Mirror how `qasm_export` is wired in `root_view.rs`/`figure_export.rs` to minimise merge conflicts.
