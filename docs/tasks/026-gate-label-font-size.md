# Task 026 — Circuit gate label font size

## Goal and context

Give figure authors control over gate label size from the Circuit settings panel. The editor currently uses a fixed 16 px size. [Issue #26](https://github.com/AdamSmith-physics/QCDesigner/issues/26)

## Scope

Add a circuit render setting and carry it through project persistence, undo and redo, canvas layout, and native SVG. Keep wire label and editor UI sizing independent.

## Acceptance criteria

- [ ] Changing the setting updates plain text and LaTeX gate labels live at the same nominal size.
- [ ] Cached gate LaTeX recompiles on size changes and is reused across frames.
- [ ] Gate layout and SVG match the configured size, with room for enlarged labels in their boxes.
- [ ] Saved projects round-trip the setting, older projects default to 16 px, and undo and redo restore it.

## Verification

Run `cargo test --locked` and `git diff --check main...HEAD` in the task worktree. In the editor, place plain-text and LaTeX gates, change the size, compare SVG with the canvas, and try undo, redo, and project save/reopen.

## Risks and implementation notes

Use the existing render settings, undo, and LaTeX cache paths so loading a project and editing a label use the same configuration.
