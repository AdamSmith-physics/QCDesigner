# Task 077 — Standalone TikZ export

## Goal and context

Quantikz export needs the `quantikz` package. Some papers and journals want the figure as plain TikZ. Add an export that writes a compilable standalone `.tex` file whose `tikzpicture` reproduces the editor figure, so it needs only TikZ. [Issue #77](https://github.com/AdamSmith-physics/QCDesigner/issues/77)

## Design decisions

- **Geometry-based.** Generate TikZ from the same shared layout and label measurements that the SVG exporter uses (`src/layout.rs`, `src/svg_export.rs`), not from a semantic gate-by-gate translation. This keeps the figure the same as the editor, SVG, PNG and PDF, and covers every gate type, measurement, classical wire, reset, routed result and feedback condition the SVG already draws. Reuse the SVG writer's geometry code rather than duplicating it: factor the shared drawing description out if that keeps both exporters simple, without changing SVG output.
- **Output.** A complete document: `\documentclass[tikz,border=2pt]{standalone}`, `\usepackage{amsmath,amssymb}` if math labels need them, then one `tikzpicture` with a comment header (generator, note that coordinates come from the editor layout). Users can copy the `tikzpicture` into their own document. Use only core TikZ and `\usetikzlibrary` entries that ship with TeX Live (for example `arrows.meta`, `calc`) — never the `quantikz` package.
- **Units.** Convert the layout's pixels to a fixed TikZ unit (for example 1 px = 0.5 pt, or a documented scale) so line widths, gate sizes and font sizes stay in proportion. Put scale and colours in named `\def`s or `\tikzset` styles at the top so users can adjust them.
- **Labels.** LaTeX labels are emitted as math (`$...$`); plain-text labels are escaped and use `\text{}` or plain nodes. Nodes use a fixed minimum width from the layout so gate boxes keep the editor's size; text is centred. The editor's selected font is not embedded: TikZ output uses the document's LaTeX fonts, which is the point for paper figures. Say so in the header comment and README/roadmap note.
- **Unsupported features.** If any gate or feature cannot be drawn, return an error that names the feature, column and wire (as `QuantikzError` does), never silently drop it. Aim for no unsupported features, since the geometry comes from the SVG layout.

## Scope

- A new `src/tikz_export.rs` (and any shared-geometry refactor of `svg_export.rs`), an "Export TikZ" entry beside the existing LaTeX export in the title bar menu, saving with the existing save dialog (default name `circuit-tikz.tex`), with errors shown as notifications.
- Tests: output structure for representative circuits (empty-ish, Bell, measurement with classical wire, routed result with arrow, feedback condition, reset and ended wire, wide math label, CNOT/SWAP/CZ/controlled phase/block gates), the escaping of special characters in plain-text labels, no `quantikz` string in the output, determinism, and a pdfLaTeX compile test that runs when `pdflatex` is installed (skips otherwise) over a circuit using every gate family.
- Update `docs/ROADMAP.md` (optional exporters paragraph and a row if useful) and README export notes, if any.

Out of scope: OpenQASM/Qiskit, changing existing exporters' output, embedding fonts.

## Acceptance criteria

- [x] "Export TikZ" writes a `.tex` file that compiles with plain `pdflatex` (no quantikz) and whose rendered figure matches the editor's layout for the Bell circuit and a circuit with measurement, classical wires, reset and feedback.
- [x] Every gate family the SVG exporter draws is drawn by the TikZ export, or reported as an error naming the feature, column and wire.
- [x] LaTeX and plain-text labels render correctly, special characters (`&%$#_{}~^\`) in plain text are escaped.
- [x] The SVG, PNG, JPEG, PDF and Quantikz outputs are unchanged (existing tests plus a check that SVG output for the reference circuits is byte-identical to before).
- [x] The full test suite passes, including the pdfLaTeX compile test when pdflatex is available.

## Verification

From the task worktree, always with `< /dev/null` and `--locked`: `cargo test --locked`, `cargo build --release --locked`, `git diff --check main...HEAD`. Also compile an exported file with `pdflatex` and look at the PDF (convert a page to PNG to inspect it) beside the SVG of the same circuit.

## Risks and implementation notes

TikZ's own text widths differ slightly from the editor's measurements, so keep gate boxes at the layout size and centre the text rather than letting nodes size themselves. Curved connectors (routed results, feedback, spline link styles) need Bézier or `\draw ... .. controls ..` paths; check against the SVG path data. Keep the SVG exporter's output byte-identical.
