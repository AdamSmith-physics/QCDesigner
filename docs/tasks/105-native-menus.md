# Task 105 — Native menus, shortcuts and About dialog

## Goal and context

`src/app.rs` builds a minimal menu bar: the app menu is named "gpui-menu" (a placeholder) and holds only Quit, File has Open/Save/Save As, Edit has Undo/Redo, and only Undo/Redo have key bindings. Make the desktop app feel native. [Issue #105](https://github.com/AdamSmith-physics/QCDesigner/issues/105)

## Scope

- **macOS menu bar** (GPUI `cx.set_menus`, `MenuItem::os_action`, `separator`, `submenu`, `Menu`): app menu named "QCDesigner" with About QCDesigner, (Services submenu via `cx.set_menus` system menu if GPUI supports it), Hide, Hide Others, Show All, Quit (⌘Q); File: New (⌘N), Open… (⌘O), Save (⌘S), Save As… (⇧⌘S), Export submenu (the formats from the title-bar export list, each an action); Edit: Undo/Redo, Cut/Copy/Paste/Select All as OS actions (so they work in text inputs), Delete; View: Enter Full Screen (⇧⌘F, not ⌃⌘F: macOS draws that one with the Globe key); Window: Minimize, Zoom; Help. Shortcuts show to the right automatically when bound with `bind_keys`; use platform modifier (cmd on macOS, ctrl elsewhere) like `UNDO_KEYS`.
- **Key bindings** for New/Open/Save/Save As/Export/Quit on all desktop platforms (ctrl on Windows/Linux). Make sure they do not steal keys from focused text inputs.
- **New circuit**: add a `NewFile` action that resets to an empty circuit using the same "Discard unsaved circuit changes?" confirmation path as Open (see `root_view.rs` near line 403), clears the file path/name, and clears undo history.
- **About dialog** (all desktop platforms, and web if trivial): app name, version from `CARGO_PKG_VERSION`, one-line description, copyright/licence line, link-less text for bundled fonts/icons credits pointing at the licences. Use gpui-kit's dialog facility (find the existing dialog use for the discard confirmation). On macOS open it from the app menu "About QCDesigner"; on Windows/Linux, where GPUI shows no native menu bar, add a small Help/"i" button in the title bar next to Export that opens it.
- Keep the web build compiling and its behaviour unchanged (the menu code is native-only; gate with `cfg` where GPUI's web platform lacks menus).
- Out of scope: zoom actions (task 107), an in-window menu bar for Windows/Linux, app icon, recent files.

## Acceptance criteria

- [ ] On macOS the menu bar shows the items above with their shortcuts at the right. Known limitation: Undo/Redo always appear enabled, because their handlers are global (needed so Undo works wherever focus is).
- [ ] ⌘S/⌘O/⌘N/⇧⌘S/⌘Q work; Cut/Copy/Paste/Select All work inside the name and label fields; Backspace/Delete in text fields still do not delete the selected gate.
- [ ] New asks before discarding changes, then gives an empty circuit with no file association and a clean undo history.
- [ ] About opens from the macOS app menu and the Windows/Linux title-bar button, shows the version, and closes.
- [ ] `cargo +1.100.1 test --release --locked` passes (add tests for any pure logic, e.g. which file name/state New resets); `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown` passes.

## Verification

Run cargo with `--locked` and `< /dev/null`. Launch the native app and check the menu bar and About on macOS (take care to stop only the process you started, by PID). Report what you could not check (Windows/Linux).

## Risks and implementation notes

GPUI menu API may differ from Zed's; read the gpui 0.3 source in the cargo registry. Another task (106) edits the circuit model/canvas; avoid those files. Keep `root_view.rs` edits small.
