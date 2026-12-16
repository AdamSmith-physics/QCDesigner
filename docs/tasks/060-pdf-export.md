# Task 060 — PDF export

## Goal and context

Export circuit figures as a vector PDF for papers, using the existing standalone SVG so geometry, plain text and LaTeX labels match SVG, PNG and JPEG export. [Issue #60](https://github.com/AdamSmith-physics/QCDesigner/issues/60)

## Scope

Add PDF to the Export menu next to SVG, PNG and JPEG. Convert the generated SVG to a single-page PDF with the `svg2pdf` crate. Keep SVG serialization and layout shared. Leave a standalone TikZ exporter for another task.

## Acceptance criteria

- [ ] "PDF" appears in the Export menu with the default filename `circuit.pdf` and goes through the same save-sheet, error and cancellation path as the other figure formats.
- [ ] The PDF is one page whose size matches the SVG's logical size (one SVG pixel is one PDF point), cropped exactly like the SVG, with a transparent background and no selection or editing chrome.
- [ ] Output is vector. Plain-text labels use embedded, selectable fonts and LaTeX labels stay crisp when zoomed; no rasterised circuit content. A figure containing emoji converts its text to outlines and images instead, because colour emoji fonts are bitmap-only and vanish from an embedded font (those labels are not selectable).
- [ ] Conversion and writing run off the UI thread after the destination is chosen, like PNG and JPEG, and an existing file is only replaced once the PDF is fully written (same-directory temporary file).
- [ ] Failure, such as an unparsable SVG, is reported as an error and leaves an existing export unchanged.
- [ ] SVG, PNG, JPEG and Quantikz export are unchanged.

## Verification

In this worktree run `cargo test --locked`, `cargo build --locked` and `git diff --check main...HEAD`. Tests: a PDF produced from a representative SVG (rectangle, line, plain text) starts with `%PDF-`, has one page whose MediaBox equals the SVG size, and contains an embedded font for the text; a failed conversion leaves an existing file untouched. If `pdftoppm` or `pdffonts` exists, render a circuit with plain-text and LaTeX labels from a real export and inspect it.

## Risks and implementation notes

`resvg` pulls in its own `usvg`. `svg2pdf` takes an `svg2pdf::usvg::Tree` from the `usvg` version it re-exports, so parse the SVG again with that `usvg` and a font database loaded with the same system fonts (reuse the existing `system_fonts()` setup, including removing the macOS LastResort placeholder faces, adapting it if the `fontdb` types differ). Add the dependency with a pinned version in `Cargo.toml`, check `Cargo.lock` stays consistent with `--locked`, and keep default features off where possible while retaining text support. Decode no external SVG input from the UI.
