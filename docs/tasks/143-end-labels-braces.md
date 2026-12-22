# Task 143 — Right-hand wire labels and braces

Issue: #143. Stacked on task 142 (barriers and slices); developed from task 137 in parallel with it.

## Goal and context

A wire can be labelled at its start but not at its end, and a label belongs to one wire. Papers label output states, and use a curly brace to give several wires one label, such as a register or a Bell state.

## Scope

- **Right-hand label:** each wire can have a label at its right end, plain or LaTeX, independent of the left one.
- **Brace:** a label for two or more consecutive wires, on either side, with a curly brace between it and the wires, centred on the range. The brace points towards the label.
- **A wire end holds one thing:** its own label or a place in one brace. Adding a brace over wires that have labels on that side is refused with a reason, or replaces them in one undoable step after making that clear. Nothing is lost silently.
- **Panel:** the Wire labels section gains a side choice (Left, Right) and a "Wires" range, so that one wire gives a plain label and several give a brace. Existing left labels work as before, and clicking a label on the canvas opens it as now, on both sides.
- **Canvas:** right-hand labels sit after the end of the wire, clear of the quantum/classical wire-end toggle, the add-column behaviour and scrolling. Zoom, fit to window and centring count them.
- **Rows:** adding rows leaves braces alone. Removing rows shrinks a brace to the remaining wires; one left with a single wire becomes a plain label. Undo restores it exactly.
- **Wire that has ended or is classical:** a right-hand label is still allowed and placed at the figure's end.
- **Outputs:** canvas, SVG, PDF, PNG, JPEG and TikZ agree, on transparent backgrounds too. The exported area includes the labels and braces, and a brace scales with its height without distorting its stroke.
- **Quantikz:** `\rstick{}`, `\lstick[n]{}` and `\rstick[n]{}`.
- **OpenQASM and Qiskit:** unaffected; labels have no meaning in code.
- **Import from Quantikz:** `\rstick` and spanning `\lstick`/`\rstick` are read instead of noted, on the first and last cells. `brackets=none/left/right/both` other than the default is noted. A spanning label in the middle of a circuit stays refused.
- **Project file:** version 18; these labels are accepted only from version 18. Older files load unchanged. (Versions 16 and 17 belong to tasks 141 and 142.)
- **App version:** 0.7.0 in `Cargo.toml` and the QCDesigner entry of `Cargo.lock`.

### Not in scope

Braces over non-consecutive wires, square or round brackets, labels in the middle of wires.

## Acceptance criteria

- [x] Labels and braces can be added, edited and removed on both sides, each edit being one undo step.
- [x] Rendered figures were inspected for one to many wires, long and LaTeX labels, both sides, classical and ended wires.
- [x] Quantikz output compiles and round-trips.
- [x] Output for circuits without these labels is unchanged apart from the project version.

## Verification

- `cargo +1.100.1 test --release --locked < /dev/null`
- `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown < /dev/null`
- Compile Quantikz output with a local LaTeX where available.
- Manual: the editing steps above in the app, with zoom and fit to window.

## Implementation notes

`WireLabel` also carries the wire's classical flag, so right-hand labels and braces may be cleaner as separate data. Keep new code in its own files where natural, since tasks 141 and 142 change nearby code.

### As built

- Data: plain left-hand labels stay in `WireLabel`. Right-hand labels and braces are `SpanLabel`s (`models/span_labels.rs`), saved as `span_labels` only when there are any.
- A brace over a wire that already has a label on that side is refused, naming the wire. Nothing is replaced. Stretching an existing label keeps its text and is one undo step; blank text removes a right-hand label or brace.
- Removing rows is still refused when it would drop a label altogether: a plain label on a removed wire, or a brace whose wires are all removed. A brace with one remaining wire becomes a plain label.
- Panel: a Left/Right choice, the wire grid for the first wire, and minus/plus (or Shift-click) for the range. A range that cannot be extended says why after the attempt.
- A label of only spaces is removal. One already in a file blocks nothing and is cleared if a brace covers it.
- Layout (`end_labels.rs`): plain left labels do not move; a braced label sits left of its brace. Braces are stroked at the line thickness with a fixed width (`max(8, 3 x thickness)`). Measured wire labels are keyed by `LabelKey` (`Wire` or `Span`), in the exporters and for the canvas's LaTeX labels. A brace's arms are shortened where rows are tight and lines thick, so neighbouring braces never meet.
- Canvas: right-hand labels follow the wire-end toggles, after the free columns. The column exists only when there is something to show, so a right-hand label is added from the panel.
- Quantikz export: `\rstick` goes in the closing cell, `\lstick[n]` and `\rstick[n]` in the first wire's cell.
- Import: an `\rstick` counts as ending its wires when nothing drawn follows it on the wires it spans, counting multi-row gates, control, swap and vertical lines; a line that only crosses a labelled wire in the label's own column carries the wire on only when a labelled row has further cells after that column. A brace in the first column is kept under such a line, as a single `\lstick` there is. A single-wire one elsewhere is noted as ignored; a spanning one elsewhere is refused. Overlapping labels, and labels reaching past the last wire, are refused. A brace with no text is noted. A non-default `brackets=` is noted and the usual brace drawn; `brackets=both` is not noted.

### Not verified

Canvas and panel pixels have not been looked at in the running app; headless tests cover layout size, centring, clicks and the panel's editing steps. Exported figures were inspected, with plain-text widths measured by resvg rather than the editor's text system.
