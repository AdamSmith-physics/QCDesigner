# Task 097 — Editable circuit name, used as the default file name

Issue: #97

## Goal and context

The title bar shows a fixed placeholder ("Circuit Title", `constants::titlebar::TITLE_PLACEHOLDER`) and files default to `circuit.qcd`, `circuit.svg`, `circuit.tex`, and so on. Let the user name the circuit and use that name as the default file name. The web build downloads files with no dialog, so there the file name must be the circuit name. On desktop the name is only the default offered in the save dialog, which the user can still change.

## Scope

- Store a circuit name in the document model (`CircuitDocument`) and in the project file. Bump the project version (currently 12) with a `name` field that older files lack; older files must still load (name empty). Add a golden/round-trip test for it and a test that a version 12 file without the field loads.
- Replace the placeholder label in the title bar (`render_titlebar` in `src/views/root_view.rs`) with an editable name: for example click to edit an inline input, Enter or blur commits, Escape cancels, empty means the placeholder is shown again. Keep the existing `project_path` file-name display in sync (it shows the opened file's name today; decide what is least confusing and document it in the spec follow-up).
- A pure, unit-tested helper that turns the name into a safe file stem (strip or replace path separators and characters not allowed in file names on Windows/macOS/Linux, trim dots and spaces, cap the length, fall back to `circuit` if nothing is left) and builds `<stem>.qcd`, `<stem>.svg`, `.png`, `.jpg`, `.pdf`, `.tex`, `.tex` for TikZ (keep a distinguishing suffix such as `-tikz` as today), `.qasm`.
- Use it for the default file name on desktop (`write_project`, `export_figure`, `save_source` callers) and for the download name on web (`web_files::download` callers). When a project has been opened from or saved to a path on desktop, keep today's behaviour for plain Save (it overwrites that path); the name only changes the default for Save As and exports.
- Editing the name marks the document as having unsaved changes (the same dirty tracking Save uses) and is undoable only if that is simple; otherwise it need not be in the undo stack.
- Exports that embed a title are out of scope unless one already exists.

Out of scope: renaming files on disk, a new menu, multi-document support.

## Acceptance criteria

- [x] The circuit name can be edited in the title bar on desktop and web builds, and survives Save then Open.
- [x] Default file names in desktop dialogs and web downloads use the sanitised name; an empty name gives today's `circuit.*` names.
- [x] A project file from before this change still loads; a golden test pins the new format.
- [x] Unit tests cover sanitising (separators, reserved characters, length, empty, only dots/spaces, unicode).
- [x] `cargo +1.100.1 test --release --locked < /dev/null` passes; `cargo +nightly-2026-10-31 check --release --locked --target wasm32-unknown-unknown < /dev/null` passes; the web build still builds with `scripts/build-web.sh`.

## Verification

- Native tests and the wasm check above. Run the desktop app and the web bundle (`python3 -m http.server`) if tools allow, rename the circuit, Save and Export, and report what was exercised.

## Risks and implementation notes

- Keep wasm-specific code behind `cfg(target_family = "wasm")`. Always run cargo with `< /dev/null` and `--locked`.
- The text input in the title bar must not steal keyboard shortcuts while not focused (the editor uses key contexts; see `EDITOR_CONTEXT` in `src/app.rs`) and must keep the title bar draggable.
- Project format changes need a version constant and a version gate like the existing `*_VERSION` constants in `src/project_file.rs`.

## Implementation notes

- The name lives in `CircuitDocument::name` and in the project file as `name` (version 13; older files open unnamed, and a name in a file older than 13 is rejected like other gated fields). It is part of `Project::capture`, so editing it marks the document unsaved, and `Circuit::set_name` records one undo step.
- Title bar: the name is an always-present borderless `Input` that looks like a label until hovered or focused. This avoids click-versus-window-drag ambiguity; only the field itself does not drag, the rest of the bar still does. Enter or blur commits (trimmed, line breaks become spaces), Escape restores the stored name, and an empty name shows the "Circuit Title" placeholder. Save, Open and every export commit a pending edit first. Undo and Redo and Open refresh the field.
- `project_path` still shows the opened file's full path, muted, beside the name. The two are independent: the name is document data, the path is where the file lives. Opening a legacy file does not copy its file name into the circuit name.
- File names: `src/file_names.rs` turns the name into a stem (`/ \ : * ? " < > |` and control characters become `_`, tabs and line breaks become spaces, dots and spaces trimmed, 100 byte cap on a character boundary, Windows device names get a trailing `_`, empty gives `circuit`). Web Save and exports always use it. Desktop Save As and the export dialogs offer it; plain desktop Save still overwrites the current path. An unnamed project opened from a file keeps offering that file's name for Save As and the web Save, as before.
