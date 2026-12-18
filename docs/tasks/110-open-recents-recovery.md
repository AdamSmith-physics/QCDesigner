# Task 110 — Drag-and-drop open, Open Recent, crash recovery

## Goal and context

Issue #110. Opening a circuit currently needs File > Open. Add three conveniences, now that unsaved-change prompts exist (task 109: `confirm_discard`, `quit_guard`, `RootView::refresh_unsaved`, `use_document`).

## Scope

1. **Drag and drop (native, and web if GPUI supports file drops there):** dropping a `.qcd` project file on the window opens it, going through the same path as File > Open (including the unsaved-changes prompt and load validation). Dropping other file types, several files, or a directory shows a short notification, never a crash.
2. **File > Open Recent (native menu):** a submenu listing the last ~10 opened or saved project files (most recent first, de-duplicated, missing files are skipped/removed when chosen with a notification), plus "Clear Menu". Persist the list across launches (use the same settings/config location the app already uses for `AppSettings` if any; otherwise the platform config dir; keep it a small JSON file with a version field). Update the menu bar when the list changes (see `set_menus` in `src/app.rs`: key bindings must be bound before `set_menus`; menu items auto-enable on macOS). On Windows/Linux (no native menu) and web, skip the menu (web has no stable file paths) but keep the data model testable.
3. **Autosave and recovery (native):** while the circuit has unsaved changes, periodically (e.g. every 30 s, and debounced after edits) write a recovery copy (same project JSON format) to an app-data recovery directory, never over the user's file. Remove the recovery copy on successful save, on confirmed discard, and on a clean quit. On startup, if a recovery copy exists, offer 'Restore' / 'Discard' in a dialog; Restore opens it as an unsaved document (title shows it is recovered, dirty state set so quit prompts). Handle corrupt or unreadable recovery files gracefully (notify, delete). Web: out of scope.

Out of scope: Save-button in the discard prompts, cloud sync, multiple windows.

## Acceptance criteria

- [ ] Dropping a valid `.qcd` file opens it (with the discard prompt when the current circuit is dirty); invalid/other drops give a notification.
- [ ] Open Recent lists recent files, opens one on click, survives restart, de-dupes, handles missing files, and Clear Menu works.
- [ ] A forced kill (kill -9) with unsaved changes leaves a recovery copy that is offered on next start; Restore works; a normal save/quit leaves none behind.
- [ ] Persistence read/write and recovery logic have unit tests (use temp dirs, no global state).
- [ ] `cargo +1.100.1 test --release --locked` and `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown` pass.

## Verification

Cargo with `--locked` and `< /dev/null`. Test pure logic (recent list ops, path de-dupe, recovery file naming and cleanup decisions, startup detection) in unit tests. If you can drive the native app, record any PID and stop only it; say plainly what you could not verify.

## Risks and implementation notes

- GPUI 0.3 pitfalls seen in this repo: a context-less global key binding swallowed Escape (never add one); macOS menu items are enabled by `is_action_available`, so disabled flags may be overridden.
- Recovery copies must not appear in Open Recent, must not be touched by drop handling, and must never overwrite user files. Do not write outside the app's own directories.
- Writing files on a timer must not block the UI thread for large circuits (100 wires); use a background task.

## Known limitations

- Two running instances share one recovery file (`autosave.qcdrecovery`); the later writer wins and a second launch would offer the first instance's live copy.
- An autosave write in flight at quit can, in a tiny window, leave one stale copy that is offered at the next start.
- If the Restore/Discard prompt is closed unanswered, the copy is kept and autosave stays off for that session.
- The Open Recent "Clear Menu" item may appear enabled on macOS when the list is empty (menu items are enabled by action availability); it does nothing then.
- Project and recovery files are read whole, with no file-size cap, as File > Open already does.
