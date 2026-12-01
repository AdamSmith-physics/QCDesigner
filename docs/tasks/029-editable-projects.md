# Task 029 — Save and reopen editable circuit projects

## Goal and context

Let users return to a circuit after exporting it and make further edits. [Issue 29](https://github.com/AdamSmith-physics/QCDesigner/issues/29)

## Scope

Implement File → Save, Save As, and Open via native dialogs and a versioned JSON project format with the .qcd extension. Use the existing document model and validation. Keep transient editor state and GPUI label caches out of the project, rebuilding them after a successful load. Keep SVG export separate.

## Acceptance criteria

- Round-trip dimensions, all figure settings, gate types, columns, ordered operands, label text, and LaTeX mode. Reopening the same project reproduces the figure and allows normal editing.
- Save uses the current file after a successful save or open. A new circuit prompts for a filename. Save As always prompts for a destination, using the current project directory and filename when available. Adopt the chosen path only after a successful atomic write. Cancellation or write failure preserves the current path and any unsaved edits.
- Opening a project replaces the active document only after successful parsing and validation. Give the user an explicit chance to keep unsaved edits before replacement. Cancellation and read errors preserve the active document and its path. Reject unsupported versions, invalid dimensions or settings, and illegal gate placements with an understandable error.
- Show the current project path in a muted theme-relative color beside the circuit title after a successful Save, Save As, or Open. Shorten long paths from the start, reveal the full path on hover, and keep the title-bar buttons accessible. Omit the path before the first save or open.
- Clearing selection and rebuilding labels on successful load refreshes the canvas and both settings panels. Guard concurrent file actions and preserve edits made during asynchronous saves or opens.

## Verification

Run cargo test --locked, cargo check --locked, and git diff --check. Test project round trips, reversed CNOT, LaTeX and nondefault settings, empty circuits, malformed files, unsupported versions, and invalid gate overlap. Exercise Save, Save As, and Open from the File menu where feasible. Verify equivalent export geometry after round trip and document manual checks still outstanding.

## Risks and implementation notes

Use the existing SVG save path as an example for asynchronous dialogs and atomic writes. Keep the project schema separate from GPUI state and document how to identify its version. Undo and redo are a later task.

## Version 1 project format

The save dialog suggests `circuit.qcd`. The file is UTF-8 JSON with a top-level integer `version` set to `1`, positive `rows` and `columns` allowing up to 10,000 cells, `figure` settings, and a `gates` array. Version 1 supports single-qubit gates and CNOT. Each gate stores its operation, zero-based column, ordered zero-based operands, label text, and LaTeX toggle. Gate IDs are allocated anew when loading. Project files contain the editable circuit data, including labels and styles.

## Title-bar resize verification

A temporary macOS GPUI test window verified a long path at 1280, 650, and 450 logical pixels. The shaped text shortened on resize and retained its filename end. The action group kept its width and stayed inside the viewport. The normal test build uses the existing dependencies.

## Manual verification

Launch the task worktree. Build a Bell circuit with a reversed CNOT, a LaTeX label, and a non-default row gap, then use File → Save and export an SVG. Edit the circuit and open the saved file. Cancel the discard prompt once and verify the active edit remains. Open again and confirm, then check the settings, export the SVG again, and compare against the first export. Save a new edit and reopen to confirm Save updated the same file. Cancel an Open dialog and try a malformed file to confirm that the active project remains editable.

Use File → Save As to save a project under a different name. Make another edit and choose Save, then open both files to confirm only the new file received that edit. Cancel Save As and verify that Save continues to use the current file.

Check the title bar before saving, after Save, and after Save As to a different directory. Use a long path and resize from a wide window to a narrow one. Confirm the visible text shortens from the left as the width decreases, the filename remains visible as space allows, hovering shows the full path, and the title-bar buttons stay accessible. Cancel Save As and Open to confirm the displayed path stays the same.
