# Task 084 — Separate file I/O from project and export logic

Issue: #84

## Goal and context

A web build (roadmap row 16, spike #81) cannot use file paths, `tempfile` or native dialogs. Project saving/loading and figure/text export should therefore produce and consume bytes, with paths and atomic temp-file saves confined to one desktop-only helper. Desktop behaviour must not change. This is independent of the gpui upgrade (#82/#83); do not touch files that task changes beyond what is listed here (`Cargo.toml`, `Cargo.lock`, `src/app.rs`, `src/main.rs`, components).

## Scope

- Add `Project::from_bytes(&[u8]) -> Result<CircuitDocument>` and `Project::to_bytes(&self) -> Result<Vec<u8>>` (pretty JSON plus trailing newline, exactly as written today). Reimplement `Project::read(path)` and `Project::write(path)` as thin wrappers, so the existing tests keep working unchanged.
- In `src/figure_export.rs`, split `save_figure` into a pure `render_figure(svg, format) -> Result<Vec<u8>>` and the path-based `save_figure`, which writes the bytes. `save_text` likewise takes bytes via a shared helper.
- Add one helper, `src/file_io.rs` (cfg to non-wasm where it uses `tempfile`/`std::fs`): `write_atomic(path, bytes) -> Result<()>` with the current behaviour (temp file in the same directory, sync, persist; the original file is untouched on failure). `Project::write`, `save_figure` and `save_text` all use it, so there is one copy of the atomic-save logic.
- Gate system font discovery: in `figure_export.rs`, `Database::load_system_fonts()` stays on non-wasm targets, and on `target_family = "wasm"` only the bundled fonts are loaded. Do not add a wasm build or target; only the cfg split.
- Out of scope: dialogs, `root_view.rs` flow, any wasm target, new dependencies.

## Acceptance criteria

- [ ] `from_bytes`/`to_bytes`, `render_figure` and `write_atomic` exist with unit tests (round trip; invalid JSON; version bounds; atomic write leaves the original intact on failure; `render_figure` output starts with the PNG, JPEG or `%PDF` signature).
- [ ] All existing tests pass unchanged in intent; the total is at least 281 plus the new tests.
- [ ] Saved project files are byte-identical to those written before this change (add a test comparing `to_bytes` with the legacy writer output for one reference circuit, or an equivalent golden check).
- [ ] No `std::fs`, `tempfile` or `Path` remains in the byte-level functions.

## Verification

- `cargo test --release --locked < /dev/null` in the worktree, using the pinned toolchain of `main` (Rust 1.96.0, the default `cargo` on this machine).
- `cargo build --release --locked < /dev/null`.

## Risks and implementation notes

- Preserve error messages that tests or the UI depend on (`Could not read ...`, `Could not replace ...`, `Invalid project JSON`, version errors).
- Keep the executor use in `root_view.rs` as is; only change call sites if a signature must change.
