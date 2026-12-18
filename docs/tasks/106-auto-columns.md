# Task 106 — Grow the circuit length automatically

## Goal and context

The grid has a fixed number of columns set by the user, so the user runs out of room and must resize by hand. Keep free columns at the end automatically. [Issue #106](https://github.com/AdamSmith-physics/QCDesigner/issues/106)

## Scope

- Define `MIN_FREE_COLUMNS` (default 2) in the model. After any operation that places or moves a gate (placement, reassignment, block/controlled-gate edits, measurement routing, open/import), if fewer than `MIN_FREE_COLUMNS` empty columns follow the last occupied column, grow the grid so exactly that many remain. Growth is part of the same undo step as the triggering edit (one undo reverts both).
- Never auto-shrink the grid; the existing manual columns control still lets the user shrink down to the used columns. Opening a project that already has fewer free columns grows it (not an edit; do not mark as modified if the current "modified" logic allows it).
- The cell cap (`MAX_CELLS`) still applies: when growth would exceed it, grow as far as allowed and never error on a legal placement; if no legal growth is possible, report as today.
- The columns control in Circuit Settings must reflect the grown value; exports still crop unused outer columns (check SVG output of a circuit whose grid grew is unchanged).
- Scroll behaviour: the canvas should stay where the user is working (no jump) when the grid grows.
- Out of scope: zoom/pan, more wires, menus.

## Acceptance criteria

- [ ] Placing a gate in the last-but-one column (leaving fewer than 2 free) grows the grid so 2 free columns remain; one undo removes both gate and growth.
- [ ] A new empty circuit starts with 3 columns (`DEFAULT_COLUMNS`) and keeps at least `MIN_FREE_COLUMNS` (2) free when it grows.
- [ ] Goldens and exports are unchanged for existing circuits (SVG crops).
- [ ] `cargo +1.100.1 test --release --locked` passes with new tests; wasm check `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown` passes.

## Verification

Run cargo with `--locked` and `< /dev/null`. Run the native app and place gates near the right edge (stop only your own process, by PID); report what you could not check.

## Risks and implementation notes

Another task (105) edits `src/app.rs` and the title bar; avoid those. Undo grouping: see how resize/placement already records one step in `Circuit` (src/models/circuit.rs).
