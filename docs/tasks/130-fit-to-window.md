# Task 130 — Fit-to-window zoom

## Goal and context

Issue #130. Zoom (task 107, merged) has zoom in/out/100% in the Gate Palette tab strip (`GateSelectorView::zoom_controls()` in `src/views/gate_selector_view.rs`) and shortcuts handled in `CircuitView::handle_key_down` (`src/views/circuit_view.rs`). There is no way to see the whole circuit at once.

## Scope

- Add a "Fit to window" action: sets the zoom so the whole circuit (including labels and the canvas margins) fits the viewport, clamped to the existing zoom limits, and re-centres (the centring is done in the same frame since task 107; reuse that path). Never zooms in past 100% for fit (small circuits stay at 100%), but zooms out as far as the minimum.
- UI: a small "fit" icon button in the zoom controls next to the percentage (add the button inside `zoom_controls()` without restructuring it; another task adds palette groups in the same file), shortcut Cmd/Ctrl-9 handled in `handle_key_down` next to the other zoom shortcuts, and a View menu item "Fit to Window" (see `menu_bar()` in `src/app.rs`; bind keys before `set_menus`; the shortcut must go through the canvas's existing key handling or an `EDITOR_CONTEXT`-scoped binding, never a context-less global binding).
- Tooltip text: "Fit circuit to window".
- Not in scope: auto-refit on resize, minimap.

## Acceptance criteria

- [ ] Fit zooms out so a large circuit (e.g. 30 columns x 60 wires) is fully visible without scrolling; a small circuit stays at 100%.
- [ ] Button, shortcut and View menu item all work; zoom label updates; the result is centred without a one-frame jump.
- [ ] Unit/GPUI tests for the computed fit zoom (including limits and zero-size viewport) and the same-frame centring.
- [ ] `cargo +1.100.1 test --release --locked` and the wasm check pass.

## Verification

Cargo with `--locked` and `< /dev/null`. Say plainly what you could not verify visually.

## Risks and implementation notes

Other tasks in flight: 128 (palette groups in `gate_selector_view.rs`), 129 (copy/paste: edits `circuit_view.rs` and `app.rs`), 127 (panel width). Keep edits small and localized to minimise merge conflicts.
