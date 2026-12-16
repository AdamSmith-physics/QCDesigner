# Task 075 — Wire-end quantum/classical toggle button

## Goal and context

Today a wire is switched between quantum and classical only in the wire settings tab (the "Classical wire" switch, backed by `Circuit::set_wire_classical` and its blocking rules). Roadmap row 14b asks for a button at the end of each wire in the editor so the switch is one click away. [Issue #75](https://github.com/AdamSmith-physics/QCDesigner/issues/75)

## Scope

- In the circuit editor canvas, add a small button just past the last column of each wire. It shows the wire's current kind (quantum or classical, for example a Q or C glyph or a single/double-line icon) and toggles the wire's classical flag on click. It is an editing control only: it never appears in SVG, PNG, JPEG, PDF or Quantikz output, and it must not change the figure layout or the exported crop.
- It acts on exactly the same state as the settings-tab switch: `Circuit::set_wire_classical`, using `wire_classical_disabled_reason` for blocking. One click is one undo step. The settings tab and the button stay in sync.
- When switching is blocked (for example a gate or routed result would be stranded, or the wire is classical only because of a classical-output measurement rather than its label), the button is disabled and its tooltip gives the reason, as the switch does. Show the notice in the same style as other blocked edits; never refuse silently.
- The button reflects the wire's state at the end of the row (the last column), so a wire that is classical after a measurement shows classical but cannot be toggled by the label flag; the tooltip explains this.
- Use theme colours and the existing button/tooltip components so dark mode works. Selecting a wire's button should also select that wire in the settings tab if the existing wire-selection mechanism makes that natural; otherwise leave selection alone and report.

Out of scope: per-column wire state changes (the meter and Reset gates already do that), changing blocking rules, and export changes.

## Acceptance criteria

- [ ] Every wire row has a toggle at its right end showing quantum or classical; clicking it switches the wire and it appears in the canvas and settings tab immediately. (Implemented; open until the manual canvas check below is done.)
- [x] Where the settings-tab switch is blocked, the button is disabled with the same reason.
- [x] Undo and redo restore the wire in one step each.
- [ ] Exports (SVG, PNG, JPEG, PDF, Quantikz) are unchanged by the button's presence; a test shows the SVG for a circuit does not depend on it. (Structural only so far: the toggle lives in the canvas view and the SVG writer takes no toggle state; no dedicated test yet.)
- [x] Existing projects open unchanged; the project file format does not change.
- [x] The full test suite passes.

## Verification

From the task worktree, always with `< /dev/null` and `--locked`: `cargo test --locked`, `cargo build --release --locked`, `git diff --check main...HEAD`. Manual check: toggle a wire on the canvas, compare with the settings tab, undo, try a blocked wire, export SVG and confirm it has no button.

## Risks and implementation notes

The canvas lays out the circuit grid itself, and the button must sit outside the grid cells without shifting wire geometry, the crop, or hit regions. Reuse the layout's wire-centre positions. Keep the model change minimal; most of the logic exists already.
