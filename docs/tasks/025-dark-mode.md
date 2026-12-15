# Task 025 — Dark mode for the editor UI

## Goal and context

Make the existing title-bar theme toggle apply throughout the editor while keeping the circuit preview suitable for export. [Issue #25](https://github.com/AdamSmith-physics/QCDesigner/issues/25)

## Scope

Audit hard-coded colours across the title bar, palette, inspector, settings, tabs, inputs, and the area surrounding the circuit canvas. Use the active GPUI theme for editor chrome and preserve fixed figure colours.

## Acceptance criteria

- [ ] The existing theme toggle updates the title bar, palette, inspector, settings, tabs, inputs, and surrounding circuit area.
- [ ] The canvas keeps a white background and black figure foreground in either theme, including labels and circuit strokes.
- [ ] Selection, disabled states, and controls remain visible in both themes, and exported figure colours are independent of the editor theme.

## Verification

Run `cargo test --locked` and `git diff --check main...HEAD` in the task worktree. Toggle the theme with gates on the canvas, check the inspector, settings, and palette states, and compare SVG output across modes.

## Risks and implementation notes

Some components serve both the canvas and the palette. Allow their contexts to supply the appropriate colours.
