# Task 057 — PNG and JPEG export

## Goal and context

Export circuit figures as PNG or JPEG using the existing standalone SVG. [Issue #57](https://github.com/AdamSmith-physics/QCDesigner/issues/57)

## Scope

Add PNG and JPEG to the Export menu. Rasterize the generated SVG before encoding and saving. Keep the circuit layout and SVG serialization shared with SVG export.

## Acceptance criteria

- [ ] PNG and JPEG have distinct menu options and default filename extensions.
- [ ] A raster image uses the same crop, geometry, plain text, and LaTeX as its source SVG, at 2× logical dimensions with fractional dimensions rounded up.
- [ ] PNG preserves SVG transparency. JPEG uses white for transparent areas and a high-quality encoding setting.
- [ ] Rasterization and encoding run off the UI thread after the destination is chosen. Errors and cancellation follow the existing file action behavior.
- [ ] SVG and Quantikz still export through their existing menu options.
- [ ] Choosing any export format on macOS presents a save sheet attached to the editor window. Cancellation permits another export, and a panel presentation failure produces an error notification.

## Verification

Run `cargo test --locked`, `cargo build --locked`, and `git diff --check main...HEAD` in the task worktree. Decode both generated file formats and check scale, background, and visible content with a representative circuit containing plain-text and LaTeX labels. In the editor, export a selected circuit to each format and check that the image contains only the figure. Exercise the Export menu and its save sheet from a macOS window, including cancellation and a follow-up export.

## Risks and implementation notes

Use the SVG rasterizer with system fonts available, since plain-text labels in the SVG refer to a font family. Decode no external SVG input through the UI. Keep output allocation bounded and use the existing same-directory temporary-file save pattern.
