# Task 109 — Confirm unsaved changes on window close and quit

## Goal and context

Issue #109. File > New, Open and Cmd-Q (menu) already ask before discarding unsaved changes (see `confirm_discard` / `quit_app` in `src/views/root_view.rs`, `src/app.rs`). Closing the window with the red button, the Dock's Quit, and system-initiated quit still discard silently. On web there is no warning when the tab is closed or reloaded.

## Scope

- Native (macOS first, but Windows/Linux window close too): closing the main window by any route (red button, Cmd-W if present, Dock > Quit, system logout/restart `applicationShouldTerminate`) with unsaved changes shows the same Save / Discard / Cancel style prompt as New/Open and honours Cancel by keeping the app open. Look at `src/main.rs` (`on_window_closed`, quit handling) and GPUI's `window.on_window_should_close` / `cx.on_app_quit` hooks.
- Web: register a `beforeunload` handler that is active only while there are unsaved changes (browsers show their own generic prompt).
- Not in scope: autosave/recovery (task 110), menu changes.

## Acceptance criteria

- [ ] With unsaved changes, the red close button, Dock Quit and Cmd-Q each show the prompt; Cancel keeps the window and document; Discard closes. (The prompt is Cancel / Discard Changes, the same as New/Open; "Save then close" is deferred as a follow-up.)
- [ ] With no unsaved changes nothing is prompted.
- [ ] Web: closing/reloading with unsaved changes triggers the browser's leave-page confirmation; with none it does not.
- [ ] Existing New/Open behaviour is unchanged. `cargo +1.100.1 test --release --locked` and the wasm check pass.

## Verification

Run cargo with `--locked` and `< /dev/null`. Add unit/GPUI tests for the decision logic (dirty vs clean). Launch the native app only if you can observe it; record the PID and stop only it. Say plainly what you could not verify.

## Risks and implementation notes

Other tasks in flight edit `src/views/root_view.rs` (title bar render, task 117) and the canvas (task 118): keep edits to the close/quit code paths small. Task 110 (drag-drop, recent files, recovery) will build on this afterwards.

## Implementation notes

- macOS Dock Quit and logout: `quit_guard` adds `applicationShouldTerminate:` to GPUI's app delegate. A static `UNSAVED` flag, kept current by `RootView` (circuit observer and every place `saved_project` changes), lets the callback return Terminate Now at once when the document is clean, so logout is never blocked by a clean app. Only unsaved, unapproved work returns Cancel and starts the prompt.

## Known limitations

- Web: an uncommitted edit in a text field (not yet applied to the document) is not counted as unsaved.
- `QUIT_APPROVED` is never reset after being set.
- A quit request is dropped while a file action (save/open dialog) is pending.
- On logout, confirming after macOS has cancelled may not resume the logout.
