# Task 117 — Title bar polish

## Goal and context

Issue #117. The circuit-name box (task 97) is wider than its text, leaving a large gap before the file path shown next to it. On the web build the "file path" is meaningless, since files are opened and saved through the browser.

## Scope

- Size the name box to its content, within a sensible minimum and maximum width (named constants in `src/utils/dimensions.rs`/`constants.rs`), so the file path sits close to the name. It must still be editable, scroll or truncate gracefully for long names (max 200 characters), and not jump while typing.
- Web build only: do not show a path. Show just the file name of the last opened/saved file or nothing if there is none.
- Desktop keeps showing the path (existing behaviour); long paths are truncated with an ellipsis rather than pushing buttons off the bar.

## Acceptance criteria

- [ ] The gap between the name box and the path is small at default and with long/short names.
- [ ] Typing in the name box resizes it smoothly within min/max.
- [ ] Web shows no filesystem-style path. Desktop is unchanged otherwise.
- [ ] `cargo +1.100.1 test --release --locked` and the wasm check pass.

## Verification

Cargo with `--locked` and `< /dev/null`. Test the sizing function. View the web bundle in the browser pane only if you can build it (`scripts/build-web.sh`, see its header). Say plainly what you could not verify.

## Risks and implementation notes

Task 109 edits the close/quit code in `src/views/root_view.rs`; keep your edits to the title bar render code.
