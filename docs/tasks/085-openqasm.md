# Task 085 — OpenQASM 3 export

Issue: #85

## Goal and context

Roadmap "Optional exporters" lists OpenQASM 3 first among executable formats. Users should be able to export the circuit as an OpenQASM 3 program from the title bar's Export menu, as with Quantikz and TikZ (see `src/quantikz_export.rs`, `src/tikz_export.rs`, and `save_source`/`export_latex`/`export_tikz` in `src/views/root_view.rs`).

## Scope

- New module `src/qasm_export.rs`: `export_openqasm(&CircuitDocument) -> Result<String, QasmError>` working from the document model only (no GPUI types), so it can run anywhere.
- Mapping (use the standard library `stdgates.inc`: `include "stdgates.inc";`): qubits as `qubit[n] q;`; measurement results as classical bits (`bit[m] c;`) with one bit per classical wire (a measured qubit that ends its wire still gets a bit); H, X, Y, Z, S, T, CNOT (`cx`), SWAP (`swap`), controlled gates the standard library has (`cz`, `ccx` etc. only where the model can express them), `reset q[i];`, `c[j] = measure q[i];`. Classically conditioned gates become `if (c[j]) { ... }`. Respect the wire timeline: a classical wire carries bits after a measurement; a quantum wire restarts after a Reset.
- Anything not translatable (labelled custom blocks with no matrix/definition, arbitrary-angle gates the model cannot express, etc.) returns a `QasmError` naming the feature and its 1-based column and wire, like the TikZ exporter. Read `src/models/` first to find which gate kinds exist and how each maps; document every mapping and every refusal in the module docs.
- Wire it into the Export menu as "OpenQASM 3" with default file `circuit.qasm`, reusing `save_source`. Add the label constant next to `EXPORT_TIKZ_LABEL` in `src/utils/constants.rs`.
- Update `docs/ROADMAP.md` (optional exporters paragraph: OpenQASM 3 done, Qiskit remains).
- Out of scope: Qiskit, importing QASM, simulation.

## Acceptance criteria

- [ ] Unit tests cover each gate kind, measurement with and without wire end, reset, a conditioned gate, multi-qubit gates with control on either side, and each error path with correct column and wire.
- [ ] Output is deterministic and ends with a newline.
- [ ] Reference circuits from `src/test_circuits.rs` are exported and pinned with golden files `tests/golden/qasm/*.qasm` (`UPDATE_GOLDEN=1` rewrites, like the SVG goldens; add `.gitattributes` `eol=lf` for them).
- [ ] If an OpenQASM 3 parser/CLI is available locally (check `python3 -c "import qiskit_qasm3_import"` or `openqasm3`; do not install anything), validate the golden files with it; otherwise state that syntax was checked by hand only.
- [ ] `cargo test --release --locked` passes with at least 281 tests plus the new ones.

## Verification

- `cargo test --locked < /dev/null` and `cargo build --release --locked < /dev/null` in the worktree (default toolchain, Rust 1.96.0).

## Risks and implementation notes

- Do not touch `Cargo.toml`/`Cargo.lock`, `src/app.rs`, `src/main.rs`, or components (a separate gpui upgrade task is in flight).
- Text labels on gates are cosmetic and are not exported; say so in the module docs.
- Qubit order: wire 0 is `q[0]`. State this in the output header comment.
