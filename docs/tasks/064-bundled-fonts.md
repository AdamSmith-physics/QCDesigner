# Task 064 — Bundled open text font with a selectable figure font

Issue: [#64](https://github.com/AdamSmith-physics/QCDesigner/issues/64)

## Goal and context

Figure text (plain-text gate labels and wire labels) currently uses the platform UI font: GPUI's default text style on the canvas and the CSS `system-ui` family in SVG, PNG, JPEG and PDF. On macOS that is Apple's SF, which is awkward to embed in a publication PDF, and figures look different on each OS. Math labels already use the bundled New Computer Modern Math font through Typst.

This task bundles an open text font, makes it the default figure font, and lets the user choose another font, including any installed system font. Choosing a math font is a separate follow-up task (065) and is out of scope here.

## Scope

1. **Bundle Inter Regular** (SIL OFL 1.1). The files `src/assets/fonts/Inter-Regular.otf` and `src/assets/fonts/Inter-LICENSE.txt` are already in the worktree. Add `THIRD_PARTY_FONTS.md` at the repo root listing Inter and the existing New Computer Modern Math (GUST Font License) with their licences and sources, and mention it in the README if the README has a licence or credits section.
2. **A figure text font setting.** `RenderSettings` is `Copy` and used by value in many places, so do not add a `String` to it. Add `text_font: String` to `CircuitDocument` (`src/models/circuit_document.rs`) beside `render_settings`, default `"Inter"`, with a getter `text_font()` and a setter that trims the value and ignores an empty or whitespace-only name. `Circuit::set_text_font(name, cx)` records one undo step only when the value changes (model it on `set_gate_label_font_size`). It is saved in the project file as a top-level `text_font` field next to `figure`; a project without the field loads with the default; an empty or whitespace-only value is rejected on load. Keep the project version at 9 (unreleased); add round-trip, legacy-load and bad-value tests.
3. **Font registry.** Add a small module (for example `src/fonts.rs`) that: exposes the bundled font bytes; registers Inter with GPUI's text system at startup (`TextSystem::add_fonts`); lists selectable families (the bundled family first, then installed system families, sorted and de-duplicated, excluding names starting with `.`); and tells whether a family is available. The system family list comes from GPUI's text system if it offers one, otherwise from the shared fontdb in `src/figure_export.rs`.
4. **Use the font everywhere figure text is drawn.**
   - Canvas: the label `TextStyle` in `src/views/circuit_view.rs` and the measuring code in `src/components/gate_button.rs` and `src/svg_export.rs` must use the chosen family, so measured widths match what is drawn. The editor chrome (inspector, buttons) keeps the UI font.
   - SVG: `font-family="'<family>', sans-serif"` for the chosen family. Replace the `system-ui` special case.
   - PNG, JPEG, PDF (`src/figure_export.rs`): the shared fontdb must contain the bundled Inter (load it with `load_font_data`) as well as system fonts, so Inter works without being installed. The PDF must embed the chosen family and no `.SF*` or other system UI face when the default is used. Keep the emoji fallback behaviour.
5. **Settings UI.** In the Circuit settings tab add a "Text font" control: a dropdown/select (use the existing gpui-kit select component if there is one) listing the families from the registry, the bundled one marked "(bundled)". Changing it is one undo step and updates the canvas. Add a short muted note: "System fonts are used as installed. Check the font's licence before embedding it in a published PDF."
6. **Missing font.** If a project names a family that is not available on this machine, keep the name in the document, but draw and export with Inter, and show a muted line under the control: "<name> is not installed; using Inter." Do not change the saved name.
7. **Docs.** Update `docs/ROADMAP.md` (row 14c) to say task 064 delivers the text font and 065 will deliver the math font.

Leave for other tasks: math font choice (065), bundled bold or italic faces, per-gate fonts, font size changes, Quantikz export (it inherits the LaTeX document's fonts).

## Acceptance criteria

- [ ] A fresh project draws and exports figure text in Inter, on a machine without Inter installed.
- [ ] A PDF exported with the default font embeds Inter and no `SF`/system UI face (assert on the embedded font names in a test).
- [ ] The text font can be changed to any installed family from the Circuit settings tab; the canvas, SVG, PNG, JPEG and PDF all follow it, and label widths on the canvas match the export.
- [ ] The choice round-trips through save and open; older project files open with Inter.
- [ ] A project that names an uninstalled family opens, shows the fallback line, exports with Inter and keeps the saved name.
- [ ] Editing the font is a single undo step.
- [ ] `THIRD_PARTY_FONTS.md` lists every bundled font with its licence.
- [ ] Existing SVG/Quantikz/PDF/project tests still pass; the known failure `quantikz_export::tests::compiles_with_pdflatex_when_available` is unchanged.

## Verification

From the worktree root:

```bash
cargo test --locked < /dev/null
git diff --check main...HEAD
```

Expected: all tests pass except the known pdflatex test. Manual check on a Mac: open the app, confirm gate labels render in Inter, change the font to a system family and confirm the canvas and an exported SVG and PDF follow it, then reopen the saved file.

## Risks and implementation notes

- GPUI font registration: confirm the exact `add_fonts` signature in the pinned `gpui-pre` 0.3.9 before relying on it. If `TextStyle` cannot name a registered family by string, report this rather than working around it with a hack.
- Text widths feed layout, so any mismatch between the family measured by GPUI and the family rendered by resvg shows up as clipped or loose labels. The SVG already uses `textLength` to pin widths; keep that.
- The fontdb in `src/figure_export.rs` currently removes placeholder faces and sets a sans-serif fallback. Keep that logic working with Inter added.
- Binary size grows by about 0.6 MB (Inter Regular only).
- Inter ships under OFL 1.1 and New Computer Modern Math under the GUST Font License 1.0: keep each licence file next to its font and do not rename the fonts.
