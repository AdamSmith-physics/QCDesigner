# Task 135 — Import circuits from OpenQASM, Qiskit and Quantikz

Issue: #135

## Goal and context

The editor exports OpenQASM 3, Qiskit and Quantikz but only opens `.qcd`. Users have circuits in notebooks and papers. Let them paste source or choose a file and get an editable circuit. The mapping tables in `src/qasm_export.rs`, `src/qiskit_export.rs` and `src/quantikz_export.rs` are the starting point.

## Scope

### Interface

- **File > Import…** on macOS, and an Import button beside Open in the title bar on every platform (the web, Windows and Linux builds have no menu bar).
- A dialog in the style of `src/code_export_dialog.rs` with an editable, scrollable multi-line code box, a format selector (Auto-detect, OpenQASM, Qiskit, Quantikz), **Choose File…** (fills the box; `.qasm`, `.py`, `.tex`, `.txt`; the extension helps detection), **Cancel** and **Import**.
- An error stays in the dialog with its line number, keeps the typed text, and leaves the current circuit unchanged.
- Success goes through the existing unsaved-changes prompt, then opens as a new, unnamed, **unsaved** circuit with no file path (Save must ask where; it must never overwrite the imported source). Recovery and the quit prompt must treat it as unsaved work. Cancelling the prompt returns with the current circuit unchanged.
- Notes about ignored or approximated input appear in a notification after opening.
- File reading and size checks work on the web (`src/web_files.rs`) and on desktop.

### Shared builder

- Parsers are window-free and produce a common list of operations with source lines; one builder turns it into a `CircuitDocument` through its validated placement API.
- OpenQASM and Qiskit gates go in the earliest column where their full span (including routes and conditions) is free and program order on every shared qubit and bit is preserved. Quantikz keeps its own columns.
- A classical bit gets a classical wire, below the quantum wires, only if a condition reads it; that measurement is routed to it. Other measurements are plain meters. Later use of a measured qubit keeps the wire quantum; a later reset must be legal under the wire-state rules.
- Rotation labels use the syntax the Qiskit exporter reads back (`Rx(..)`), keeping the source's angle text (`pi/2`) instead of a decimal.
- A gate call with a name the editor does not know becomes a labelled box on its wires, with a note. It is never dropped.
- Enforce `MAX_ROWS`, `MAX_CELLS` and an input size cap before allocating. Large valid input must not be quadratic to the point of freezing the window.

### OpenQASM 2 and 3

Registers (`qreg`/`creg`, `qubit[n]`/`bit[n]`, several registers, single `qubit q;`), whole-register broadcast, the standard gates including `sdg`, `tdg`, `rx`/`ry`/`rz`, `p`/`u1`, `cp`/`cu1`, `rxx`/`ryy`/`rzz`, `ctrl(k) @ x`, both measure forms, `reset`, `barrier` (ignored with a note), comments, and `if` on one bit being 1. A user `gate` definition is skipped and its calls drawn as labelled boxes.

### Qiskit

A static reader for straight-line scripts. **Never execute Python.** Any circuit variable name; `QuantumCircuit(n, m)` and with `QuantumRegister`/`ClassicalRegister`; the methods the exporter writes plus common ones (`p`, `mcx`, `measure_all`, `barrier`); integer, register-index, list and `range(..)` qubit arguments; calls spanning lines; `with qc.if_test((bit, 1)):`. Imports, comments and unrelated output calls such as `print` and `qc.draw` are ignored. Loops, functions, `compose`, other control flow and anything else that affects the circuit are refused by line, suggesting `qiskit.qasm3.dumps(qc)` and importing that.

### Quantikz

Find the `quantikz` environment in a larger document. Read everything our exporter writes, plus `\gate[n]{..}` and `\gate[wires=n]{..}`, `\ctrl`, `\control`, `\targ`, `\swap`, `\targX`, `\phase`, `\meter`, `\lstick`, `\rstick`, `\qw`, `\cw`, `\setwiretype`, `\wire` and `wire types`. Labels keep their LaTeX, or become plain text for `\text{..}`. Decoration (`\slice`, `\gategroup`, spacing) is ignored with a note. `\octrl`/`\ocontrol` give open controls and open conditions. Textbook classical connectors from a meter to a gate, or from a measured wire, are imported with an added classical wire. Anything that changes meaning and has no equivalent is refused.

### Version

Bump the app version to 0.3.0 (`Cargo.toml` and the QCDesigner entry in `Cargo.lock`; no dependency changes). Open controls (task 136) land first as 0.2.0.

Task 136 is merged into this branch. Open quantum controls (`negctrl`, `ctrl_state`, `\octrl`, `\ocontrol`) and conditions on 0 (`!c[0]`, `c[0] == 0`, `if_test((bit, 0))`) import as such.

### Not in scope

TikZ and SVG import, evaluating Python, expanding custom gate definitions, merging into the open circuit, drag-and-drop of source files.

## Acceptance criteria

- [ ] Every golden `.qasm` and `.py` file imports, and re-exporting gives the same operations on the same qubits (exact text where the bit layout permits; document each exception).
- [ ] Exporting representative documents to Quantikz and importing gives the same gates, operands, labels, columns, wire labels, routes and conditions. Document what the format cannot carry.
- [ ] Hand-written OpenQASM 2, OpenQASM 3, Qiskit and Quantikz samples not produced by our exporter import correctly.
- [ ] No input panics or hangs: truncated, deeply nested, non-ASCII, huge register sizes and huge counts return errors.
- [ ] Refusals name the line and the construct. Nothing affecting the circuit is dropped silently.
- [ ] An import is unsaved work with no path, one step from the previous circuit's prompt, on desktop and web.
- [ ] Text editing keys work in the dialog and never edit the circuit behind it. Escape closes it.

- [ ] The app version is 0.3.0 and `--locked` builds pass.

## Verification

- `cargo +1.100.1 test --release --locked < /dev/null`
- `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown < /dev/null`
- Manual: export a circuit to each format, import it, compare; paste a sample from the web; try a bad line.

## Risks and implementation notes

- No new dependencies without asking the orchestrator.
- `place_gate` clones the document per call; watch the cost on large imports.
- `use_document` captures the document as saved. An import must not be marked saved; see `use_recovered`.
- Bind no key globally: a context-less binding once broke Escape in text fields.
- The browser file dialog must start inside the click's call stack.
- Mocked key bindings hide real handlers; test with `app::init` where possible.

## Implementation notes

Structure: `src/import/` (window-free parsers and the shared `builder`) and `src/import_dialog.rs`.

### Choices and deviations

- Input is limited to 1 MiB and 5,000 gates. The editor copies and checks the whole circuit on each edit, so larger circuits would freeze it anyway. `MAX_ROWS` and `MAX_CELLS` also apply.
- The builder places gates through the document's placement API with its per-placement wire-state check off (it is quadratic), and checks the finished document once.
- A meter gets classical output (the editor's default) only when nothing later uses its qubit; otherwise the wire stays quantum.
- A `gate` definition under a name Qiskit defines in its output is ignored with a note and the standard gate used; for the gates the editor has, only when the body is Qiskit's or `qelib1.inc`'s own.
- `p`/`u1` have no editor gate: they are boxes labelled `P(..)`. `u`, `sx`, `cy`, `ch`, `crz`, `cswap` and similar are labelled boxes; a box does not show which operand is the control.
- RXX, RYY and RZZ are labelled with the angle alone, which is what the Qiskit exporter reads.
- `if` / `if_test` / `c_if` apply to single-qubit gates only, as the editor's conditions do.
- Also accepted: `c_if`, `inv @` on self-inverse gates and S/T, `ctrl @` giving CNOT, CZ or controlled phase, and integer constants such as `n = 3` in Qiskit.
- Open controls are accepted where the editor has them: controlled NOT (any number of controls and targets), CZ (either or both ends) and controlled phase. On a gate drawn as a box (`cy`, `ch`, `crz`, `cswap`, `ccz` and so on) they are refused.
- Our OpenQASM and Qiskit exports of a CZ with both ends open are `x`, one-open-end CZ, `x`. They import as those three gates, which are equivalent and export to the same text; they are not folded back into one CZ.
- Qiskit's `qasm2.dumps`/`qasm3.dumps` write open controls as definitions named `cx_o0`, `ccx_o2` and so on. These are recognised only when the body is exactly the base gate (`cx`, `cz`, `cp`, `ccx`, `mcx`) between `x` on each open control; otherwise the call is a custom box.
- Quantikz classical connectors: a result read by a `\wire`/`\vcw` from a meter or measured wire to a gate, or by a control (`\ctrl`, `\cwbend`) on a measured wire, gets a new classical wire at the bottom, with a note. Columns are widened where the new connectors need room. A target that is not a single-qubit gate, two connectors on one gate, or a wire that both was measured and receives another result is refused.
- Qiskit indices and range arguments may use `+ - * //`, parentheses, literals (including `0b`, `0o`, `0x`), integer constants, `qc.num_qubits`, `qc.num_clbits` and `len(..)` of a register or list. Registers and `qc.qubits` may be sliced.
- Qiskit lists of numbers or angles may be kept in a variable and used as qubits or indexed. Any use that could change the list or give it another name (a method, another function, `b = a`) makes it unknown.
- A `Parameter` is labelled with its own name; if that is not a plain identifier, with the variable's. Two parameters that would get one label, or one named `pi`, `e`, `tau` or after a function, are refused where used.
- `assign_parameters` on the circuit is accepted only with exactly one argument, since `inplace` changes the circuit.
- A `\meter` subscript naming X, Y or a product of Paulis is another basis and is refused.
- Line endings `\r\n` and `\r` are read as `\n`.
- Outside gate calls the circuit may appear only as the receiver of a known read-only method or attribute, or whole (alone, or as an element of a list or tuple) as an argument of a known reading function. Every other shape is refused by line.
- A value is read only from a plain expression: numbers, names, `+ - * / // **`, parentheses, unary signs, calls and subscripts, or a list or tuple of those. Anything else, such as a comprehension, a conditional expression or `*`, makes the name unknown, and an unknown value is refused where used.
- A parameter whose label the Qiskit exporter would evaluate as a number (`pi2`, `π`) is refused; so is such an undeclared name in OpenQASM.
- Only the first option of `\gate` may give its number of wires.
- Notebook lines: `%matplotlib`, `%config`, `%load_ext`, `%pip`, `%conda`, a lone `%%time` or `%%capture` and `!` shell lines are skipped, unless they hold braces or name the circuit. `%time` is read as the statement after it. All other magics, including `%timeit` and `%run`, are refused.
- A type annotation may hold only names, dots, brackets, commas, `|`, `None` and strings, not the circuit. `:=` inside a string is refused.
- A list stays known only while it is indexed or handed whole to the circuit's own method, `len` or `print`.
- After a read-only method the circuit's method must be called, not kept; `__dunder__` attributes are refused. `qc.data` may be shown or counted (`len`, `print`, `str`, `repr`, `display`).
- A math function imported under another name is unknown.
- Reading functions are trusted by name: `print`, `display`, `len`, `run`, `transpile` and the rest of Qiskit's. Methods with those names on any object (`x.run(qc)`) are trusted not to change the circuit. A bare one that the script assigns or imports from another library (other than `IPython.display.display`) is not trusted. A `from x import *` is not inspected.
- `mcx`, `c3x`, `c4x`, `rxx`, `ryy` and `rzz` definitions are compared with the library's or Qiskit's (`mcx` up to six controls); any other body is a labelled box. Notes about ignored definitions come first.

### What is accepted and what is refused

The rule: a construct that affects the circuit and is not represented is refused with its line; a cosmetic one gets a note. Unknown commands, options and methods are refused.

- Quantikz: each command has a list of the options it may carry. Labels on wires or connectors, `partial swap`, open phase dots, several-wire measurements and unknown environment options are refused. A measurement may be bare, `Z`, `0/1`, or name its outcome (`m`, `M_1`); other settings are refused. A first-column label without `\lstick` must be plain text or label maths.
- Quantikz: `\ctrl` onto `\gate{X}` or `\gate{Z}` is CNOT or CZ; onto any other `\gate` it is a controlled phase, with a note saying it is drawn as a controlled box (no note for our own exporter's output). Onto `\phase` it is always a controlled phase. An empty `\phase{}` is a control dot.
- Qiskit: everything on a `with ...if_test(..):` line is inside the block. Statements that only read the circuit are checked in full, including those inside the braces of a string. Other circuits made from it (`copy`, `decompose`, `transpile` and so on) may only be read.
- Qiskit angles take each variable's value at that point; `pi` may be shadowed. A `Parameter` or a name never assigned stays as a symbol, with a note. A value that cannot be worked out (an unknown function, an import, `/=`) is refused where used. `^` is refused (also in OpenQASM 3, where it is exclusive or).
- OpenQASM: a definition of a standard name stands for the standard gate only for the names Qiskit defines in its output (`rxx`, `ryy`, `rzz`, `rzx`, `sxdg`, `iswap`, `dcx`, `ecr`, `ccz`, `mcx`, `csx`, `cu3`, `c3x`, `c4x`); or when it repeats `qelib1.inc`'s definition exactly (up to parameter and qubit names); otherwise it is the source's own gate, a labelled box. An unknown function in an angle is kept in the label, with a note. A name defined twice is refused.
- A note says when code export would number a measurement's classical bit differently from the source.

### Golden file exceptions

- `measured` (`.qasm`, `.py`): two measurements share a bit that no condition reads, so they import as plain meters with a bit each.
- `supported_gates.qasm`, `reset_and_end` (`.qasm`, `.py`): independent gates take the earliest column, so they may be listed in another order. The order on each qubit is unchanged.
- `empty.qasm` declares no registers, so there is nothing to import.

### What Quantikz cannot carry

Outer empty columns, the circuit name, fonts and figure settings; the difference between block gates (two-qubit, RXX/RYY/RZZ and multi-qubit all import as multi-qubit blocks); SWAP and block connection styles; a controlled phase labelled exactly `X` or `Z` (imports as CNOT or CZ); and whether a meter directly followed by a Reset ended its wire (it imports as staying quantum).

### Known limitations

- Quantikz: `\vqw` and other vertical quantum wires are refused.
- Qiskit: in indices and ranges, `/` and `**` are refused; so are loops, functions, `append`, `compose`, `remove_final_measurements`, slices of list variables, and `list.append` on a list of qubits.
- Qiskit: measuring one qubit into several bits (broadcast) is refused.
- Qiskit: edits to a copy of the circuit are refused; the message suggests importing the copy.
- OpenQASM: for `sxdg`, `rzx`, `iswap`, `dcx`, `ecr`, `ccz`, `csx` and `cu3`, which are only ever labelled boxes, a definition in the file is ignored without comparing its body.
- OpenQASM: `mcx` on seven or more controls, and `C4XGate` as Qiskit dumps it under the name `mcx`, import as labelled boxes.
- Qiskit: the circuit in a dictionary, a conditional expression, a comparison or a repeated list (`[qc] * n`) is refused.
- Qiskit writes further `mcx` sizes and open forms of them as `mcx_0`, `mcx_o6` and similar with decomposed bodies; some of these import as labelled boxes with a note.
- Phase gates and `sx` (as in transpiled circuits) import as boxes, which the code exporters cannot write back.
- `qiskit.qasm2.dumps` cannot write `if_test` circuits; use `qasm3.dumps`.

### Checked against Qiskit 2.6.3

Output of `qasm2.dumps` and `qasm3.dumps` for Bell, GHZ with `measure_all`, QFT, teleportation and a zero condition with `if_test`, Toffoli, rotations, several registers, a transpiled circuit, a custom gate and open controls all imported (a few are fixtures in `tests/fixtures/import/`). Where the Qiskit exporter accepted the imported document, the exported script had the same unitary as the original (same instructions for the `if_test` cases). It refuses the custom gate, phase and `sx` boxes.
- OpenQASM: register slices, `let`, `const`, classical variables and subroutines are refused.
- A condition on a whole register is accepted only when it has one bit.
