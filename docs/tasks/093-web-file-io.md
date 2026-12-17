# Task 093 — Open, save and export files in the browser

Issue: #93. Stacked on PR #92 (branch `feature/091-web-build`); the PR for this task targets `feature/091-web-build` until #92 merges, then is retargeted to `main`.

## Goal and context

The web build (`docs/web-build.md`) renders the editor, but Open, Save, Save As and every Export show "...not available on the web yet" (wasm stubs in `src/project_file.rs`, `src/figure_export.rs`, `src/export_dialog.rs`). Desktop file handling is path-based (`cx.prompt_for_new_path`, `cx.prompt_for_paths`, `Project::read/write(path)`, `save_figure`/`save_text(path, ..)`), which a browser cannot do. Implement the equivalents with browser APIs from the same Rust code base. Desktop behaviour must not change.

## Scope

- Save / Save As of a project (`.qcd`): download the bytes (`Project::to_bytes`) via a Blob and a temporary `<a download>`. There is no persistent path on the web, so "Save" always downloads the file; keep the document's "saved" state consistent (the title/dirty marker should reflect that a download was issued).
- Open: a file picker (`<input type=file>`, `.qcd` accept filter) reading the bytes in the browser and loading them with `Project::from_bytes` (already exists). Errors (bad file) use the existing error notification path.
- Export (SVG, PNG, JPEG, PDF, LaTeX, TikZ, OpenQASM): produce the bytes (`figure_export::render_figure` and the text exporters already return bytes/strings) and download them with a sensible default file name and MIME type.
- Menu/toolbar: Open and Save are not reachable on the web today (no native menu, shortcuts may collide with the browser). Add visible controls in the web build (for example Open and Save buttons in the title bar), cfg-gated so desktop UI is unchanged. Keyboard shortcuts may stay as they are.
- Choose the smallest design that keeps desktop code paths identical: for example a small cfg-gated module (`src/web_files.rs`) with `download(name, mime, bytes)` and `pick_file(accept) -> Future<Result<Option<(String, Vec<u8>)>>>` using `wasm-bindgen`/`web-sys` (or inline JS like `base_url` in `main.rs`), and wasm branches in `root_view.rs` that call it instead of the path-based flow. Remove the wasm stubs that become unused. Add dependencies only if necessary and keep `Cargo.lock` changes minimal.
- Fonts for PNG/PDF export: `figure_export.rs` loads system fonts on desktop and is cfg-gated off wasm. Check what PNG/JPEG/PDF export renders on the web (text may be missing without fonts). If text is missing, use the bundled fonts for the web export path; if this is large, stop, document it in `docs/web-build.md` and list it as a follow-up rather than guessing.

Out of scope: GitHub Pages deploy, size optimisation, File System Access API (persistent handles), drag-and-drop, Safari/Firefox testing.

## Acceptance criteria

- [ ] `cargo +1.100.1 test --release --locked < /dev/null` passes; desktop code paths unchanged (existing tests still pass, none removed).
- [ ] The web build (`scripts/build-web.sh <dir>`) compiles with `cargo +nightly-2026-10-31 ... --target wasm32-unknown-unknown`, and the web CI job passes.
- [ ] In a browser: Save downloads a `.qcd` that the desktop app and the web Open both load back to the same circuit; Open of a corrupt file shows an error notification and leaves the current circuit untouched.
- [ ] Each export format downloads a non-empty file with the right extension; SVG/LaTeX/TikZ/OpenQASM contents match what desktop produces for the same circuit (same code path).
- [ ] Where pure logic is added (file names, MIME types), it has unit tests runnable natively.

## Verification

- Native tests as above. Web build: `scripts/build-web.sh <dir under the scratchpad>`; serve with `python3 -m http.server` and exercise Save, Open, and each Export in the browser (Browser pane tools or manual). Report what was exercised and what was not.

## Risks and implementation notes

- Reading a picked file is asynchronous in the browser; wasm in gpui is single-threaded, so use gpui's async spawn with futures bridged from JS promises (`wasm-bindgen-futures`), not threads.
- A file-input `click()` must happen inside a user gesture; trigger it directly from the click handler's call stack where possible.
- Keep every wasm-specific line behind `cfg(target_family = "wasm")` so desktop compiles identically. Always run cargo with `< /dev/null` and `--locked`.
