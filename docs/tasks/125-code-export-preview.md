# Task 125 — Code export preview popup with copy button

## Goal and context

Issue #125. The code export options (LaTeX Quantikz, TikZ, OpenQASM 3, Qiskit/Python) currently go straight to a save dialog and write a file (see `export_latex`, `export_tikz`, `export_openqasm`, `export_qiskit` in `src/views/root_view.rs`, `EXPORT_FORMATS`, the native menu export actions in `src/app.rs`, `save_text`, and the PNG/JPEG dialog `src/export_options_dialog.rs` for a dialog pattern). Users mostly want to paste the code into their own project, so a standalone file is less useful.

## Scope

- For the four code exports (not SVG/PNG/JPEG/PDF), generate the code, and instead of saving immediately open a dialog titled e.g. "Export Qiskit (Python)" containing:
  - a scrollable, read-only, selectable monospaced text area with the generated code (use the same Input/text-area component family as elsewhere in the app, or a scrollable div if selection is supported; must allow selecting and copying any lines with the mouse and Cmd/Ctrl-C; handle long lines with horizontal scroll or wrapping, and many lines with vertical scroll);
  - a small copy button (clipboard/copy icon) at the text box's top-right corner, visible on hover of the text box, which copies the whole text to the clipboard and shows brief feedback (e.g. icon switches to a check mark for ~1.5 s);
  - buttons at the bottom: Cancel, and Save File (existing save behaviour: same default file name, extension and file dialog as today).
- Errors from the generator (e.g. unsupported gates, ambiguous angle) must still show as the existing error notification and not open the popup.
- Works on desktop and web (web Save File downloads as now; clipboard via GPUI's clipboard API, which works on web).
- Escape and Cancel close the popup. Note a past bug: a context-less global Escape binding swallowed Escape, now fixed; do not reintroduce global key bindings without a context. Enter should not trigger Save accidentally while a text area has focus.
- Dialog size: comfortable (about 640x420 px), resizing with the window; text area fills the available space.
- Out of scope: syntax highlighting, editing the code, changing the generators.

## Acceptance criteria

- [ ] Choosing LaTeX (Quantikz), LaTeX (TikZ), OpenQASM or Qiskit shows the popup with the generated code instead of the save dialog; the title-bar Export menu and the native Export menu both do this.
- [ ] The copy button appears on hover, copies the full text, and gives visible feedback.
- [ ] Cancel and Escape close it without saving; Save File saves exactly the shown text with the existing naming rules.
- [ ] Generator errors still show the existing error notification.
- [ ] Unit/GPUI tests for opening the dialog, copy button action (clipboard contents), Save callback, Cancel/Escape. `cargo +1.100.1 test --release --locked` and the wasm check pass.

## Verification

Cargo with `--locked` and `< /dev/null`. Say plainly what you could not verify visually.

## Risks and implementation notes

- Reuse the `has_active_dialog` guard pattern from the raster export dialog so two dialogs cannot stack.
- The current `save_text` helper and file naming (`file_names.rs`) should be reused, not duplicated.
