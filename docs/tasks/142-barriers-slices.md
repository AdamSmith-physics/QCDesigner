# Task 142 — Barriers and slices

Issue: #142. Stacked on task 141 (controls on any gate); developed from task 137 in parallel with it.

## Goal and context

Papers mark the steps of a circuit with dashed vertical lines, and OpenQASM and Qiskit have barriers. The app has neither and ignores them on import.

## Scope

- **Two kinds of line,** both dashed, vertical and lying on the boundary between two columns, so that they take no column of their own:
  - **Barrier:** covers a range of consecutive wires, all by default. It is an instruction, exported to code.
  - **Slice:** covers the full height with an optional title above, plain or LaTeX. It is an annotation and is not exported to code.
- **At most one line per boundary and wire;** a clash is refused with a reason. A line may sit before the first gate or after the last.
- **Gates that span wires** are never crossed, since lines lie between columns. Wide labels, connector labels and thick lines must not touch the line at default settings; widen the gap only at boundaries that hold a line, if needed.
- **Adding:** a palette group with Barrier and Slice. With an empty cell or a gate selected, the line goes on the boundary after that column.
- **Editing:** click a line to select it, with a comfortable hit area that does not steal clicks from gates. The panel sets kind, first and last wire (barrier), title and LaTeX (slice), and moves the line one column left or right. Delete, undo, redo, copy, cut, paste, duplicate, select all and marquee work, alone and mixed with gates.
- **Grid changes:** changing rows trims or extends sensibly (a full-height barrier stays full height). Column fitting counts lines, so that none is lost. Cropped exports include lines beside the outermost gates.
- **Outputs:** canvas, SVG, PDF, PNG, JPEG and TikZ agree, on transparent backgrounds too. Titles are inside the exported area.
- **Quantikz:** `\slice{title}` for a slice. For a barrier use what the installed quantikz version really supports, checked by compiling; otherwise export a full-height one as a slice and refuse or note a partial one.
- **OpenQASM and Qiskit:** barriers become `barrier` statements on the quantum wires covered, in the right order among the gates. Slices are left out.
- **Import:** barriers and slices are read instead of ignored. A barrier on non-consecutive qubits becomes one line per consecutive run on the same boundary. Gates must not move across a barrier on their wires, and gates on both sides of it must be placed on the right side. Qiskit's `barrier(label=...)` is noted or kept, not lost silently.
- **Project file:** version 17; lines are accepted only from version 17. Older files load unchanged. (Version 16 belongs to task 141.)
- **App version:** 0.6.0 in `Cargo.toml` and the QCDesigner entry of `Cargo.lock`.

### Not in scope

Group boxes, colours, solid or thick lines, lines through the middle of a column.

## Acceptance criteria

- [ ] Both kinds can be added, selected, edited, moved and removed on the canvas, each edit being one undo step.
- [ ] Rendered figures were inspected for full and partial barriers, titled slices, neighbouring wide labels and classical wires.
- [ ] Barriers round-trip through OpenQASM and Qiskit with the same order of operations on each wire; slices round-trip through Quantikz.
- [ ] Importing a circuit with barriers gives the same operations as before this task.
- [ ] Output for circuits without lines is unchanged apart from the project version.

## Verification

- `cargo +1.100.1 test --release --locked < /dev/null`
- `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown < /dev/null`
- Compile Quantikz output with a local LaTeX where available.
- Manual: the editing steps above in the app.

## Implementation notes

Lines are not gates: a separate list in `CircuitDocument` avoids making every gate rule handle them. Selection is by `GateId` today, so selection and the clipboard need a small extension rather than a second system. Keep new code in its own files where natural, since tasks 141 and 143 change nearby code.

### Decisions made while implementing

- A boundary `b` lies between columns `b - 1` and `b`; 0 is before the first column. Lines share the gates' ID space, so one selection, clipboard and undo history serve both.
- A gap that holds a line is at least 12 px (more for thick strokes); other gaps are unchanged. The whole gap is the line's hit area, so it never covers a gate. Barriers have long dashes and slices short ones.
- Slice titles that would overlap are stacked on higher levels above the circuit, without moving columns. Quantikz places its own titles, so long neighbouring titles can overlap there.
- A new barrier takes the whole free run of wires on its boundary: the run holding the marked cell or the selected gate's top wire, else the first. It is refused only when no wire is free.
- A slice title whose LaTeX does not compile shows the error in red above its line, from the line rightwards.
- Duplicate and paste look one column further when the block holds a line, so a block starting with a line can follow a circuit ending with one.
- Changing the wire count keeps a full-height barrier full height and trims others. Removing every wire of a barrier is refused with a message.
- Pasting: lines copied alone go on the boundary after the target column, as a new line does. A full-height barrier stays full height; a partial one moves with the block. A paste that would put two lines on one boundary and wire is refused.
- Code export: the barriers on one boundary are one `barrier` statement, over the covered wires that have a qubit. On import each source statement gets its own boundary, so statements are never merged; this can leave an empty column between barriers.
- Import: a barrier whose qubits cannot be read (slices, index sets) is left out with a note, as before. One inside a condition is kept unconditional, with a note. `barrier(label=...)` is noted. `measure_all` now brings the barrier Qiskit puts before it.
- Quantikz has no barrier. One covering every wire that is ever quantum is written `\slice[style=black]{}`, which our own output's importer reads back as a barrier. A partial barrier is refused, naming the column and wire.
- Quantikz import of a title mixing text and `$maths$` turns it into one LaTeX formula with `\text{..}`.
- Barriers over classical-only wires are left out of OpenQASM and Qiskit exports, which have no qubit to name.

### Known limitations

- Each imported barrier statement takes its own boundary, so a source with many barriers can now exceed the grid limit and be refused where it was accepted before. This is accepted.
- Quantikz draws a Reset's `\lstick` leftwards from its cell without reserving room, so a line just before a Reset runs through its label. The label can already overlap the gate before it without any line. Widening the column needs the label's typeset width, and another command would change what the importer reads, so the export is left as it is.
- Quantikz places slice titles itself, so long neighbouring titles can overlap there.
