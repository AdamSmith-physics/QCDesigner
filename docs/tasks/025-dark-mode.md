# Task 025 — Dark mode for the editor UI

## Goal and context

Make the existing title-bar theme toggle apply throughout the editor while keeping the circuit preview suitable for export. [Issue #25](https://github.com/AdamSmith-physics/QCDesigner/issues/25)

## Scope

Audit hard-coded colours across the title bar, palette, inspector, settings, tabs, and inputs. Use the active GPUI theme for editor chrome and preserve fixed figure colours across the entire circuit panel. Replace the title-bar theme button's text with a sun or moon icon and use a dark palette inspired by Atom One Dark.

## Acceptance criteria

- [ ] The icon-only theme button offers the moon in light mode and the sun in dark mode. It has an accessible action name and tooltip in both modes.
- [ ] Dark mode uses cool charcoal surfaces, soft foregrounds and muted blue accents inspired by Atom One Dark. The title bar, palette, inspector, settings, tabs, and inputs use the palette consistently. Light mode retains its standard palette.
- [ ] The white canvas fills the circuit panel in either theme, including the space around the figure. Labels and circuit strokes stay black, and the circuit remains centred and scrollable.
- [ ] Selection, disabled states, and controls remain visible in both themes, and exported figure colours are independent of the editor theme.

## Verification

Run `cargo test --locked` and `git diff --check main...HEAD` in the task worktree. Toggle the theme in both directions with gates on the canvas. Check the displayed icon and action name, inspect control contrast in the inspector, settings and palette, and compare SVG output across modes. Resize the circuit panel and verify that the white background fills it, the circuit stays centred when it fits, and larger circuits scroll.

## Risks and implementation notes

Some components serve both the canvas and the palette. Allow their contexts to supply the appropriate colours.
