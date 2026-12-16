# Task 064 — Bundled open text font with a selectable figure font

Issue: [#64](https://github.com/AdamSmith-physics/QCDesigner/issues/64)

## Goal and context

Figure text (plain-text gate labels and wire labels) currently uses the platform UI font: GPUI's default text style on the canvas and the CSS `system-ui` family in SVG, PNG, JPEG and PDF. On macOS that is Apple's SF, which is awkward to embed in a publication PDF, and figures look different on each OS. Math labels already use the bundled New Computer Modern Math font through Typst.

This task bundles a set of open figure fonts, makes LaTeX's default serif, New Computer Modern, the default figure font (papers are the main use), and lets the user choose another bundled font or any installed system font. Helvetica is proprietary and is not bundled; it appears in the chooser when it is installed. LaTeX labels also get a selectable math font, chosen from three bundled math fonts (scope item 8).

## Scope

1. **Bundle the figure fonts.** Bundled set, in chooser order, with the family name read from each font file: New Computer Modern (`NewComputerModern10`, LaTeX default serif, the default), New Computer Modern Sans (`NewComputerModernSans10`), TeX Gyre Heros (Helvetica-style), TeX Gyre Termes (Times-style), TeX Gyre Pagella (Palatino-style), and Inter (SIL OFL 1.1). The New Computer Modern and TeX Gyre files are under the GUST Font License; their licence texts sit next to the files (`NewCM-LICENSE.txt`, `TeXGyre-LICENSE.txt`). `THIRD_PARTY_FONTS.md` lists every bundled font with its file, source and licence. The bundled table lives in `src/fonts.rs` (`BUNDLED_FONTS`, `DEFAULT_FAMILY`).
2. **A figure text font setting.** `RenderSettings` is `Copy` and used by value in many places, so do not add a `String` to it. Add `text_font: String` to `CircuitDocument` (`src/models/circuit_document.rs`) beside `render_settings`, default `DEFAULT_FAMILY` (New Computer Modern), with a getter `text_font()` and a setter that trims the value and ignores an empty or whitespace-only name. `Circuit::set_text_font(name, cx)` records one undo step only when the value changes (model it on `set_gate_label_font_size`). It is saved in the project file as a top-level `text_font` field next to `figure`; a project without the field loads with the default; an empty or whitespace-only value is rejected on load. Keep the project version at 9 (unreleased); add round-trip, legacy-load and bad-value tests.
3. **Font registry.** Add a small module (for example `src/fonts.rs`) that: exposes the bundled font bytes; registers every bundled font with GPUI's text system at startup (`TextSystem::add_fonts`); lists selectable families (the bundled family first, then installed system families, sorted and de-duplicated, excluding names starting with `.`); and tells whether a family is available. The system family list comes from GPUI's text system if it offers one, otherwise from the shared fontdb in `src/figure_export.rs`.
4. **Use the font everywhere figure text is drawn.**
   - Canvas: the label `TextStyle` in `src/views/circuit_view.rs` and the measuring code in `src/components/gate_button.rs` and `src/svg_export.rs` must use the chosen family, so measured widths match what is drawn. The editor chrome (inspector, buttons) keeps the UI font.
   - SVG: `font-family="'<family>', sans-serif"` for the chosen family. Replace the `system-ui` special case.
   - PNG, JPEG, PDF (`src/figure_export.rs`): the shared fontdb must contain every bundled font (`load_bundled_into`, which uses `load_font_data`) as well as system fonts, so bundled fonts work without being installed; the bundled serif is the serif fallback and the bundled sans is preferred for generic sans-serif. The PDF must embed the chosen family and no `.SF*` or other system UI face when the default is used. Keep the emoji fallback behaviour.
5. **Settings UI.** In the Circuit settings tab add a "Text font" control: a dropdown/select (the gpui-component select, with grouped items) with two headers. "Bundled" lists the bundled families with their plain labels, in table order. "System" lists the installed families, with a saved family that is not installed first in that section. Changing it is one undo step and updates the canvas. Add a short muted note: "Bundled fonts are listed first and are always available. System fonts such as Helvetica appear under System only when installed. Fonts installed while the app is running appear after it restarts. Check the font's licence before embedding it in a published PDF."
6. **Missing font.** If a project names a family that is not available on this machine, keep the name in the document, but draw and export with the default family, and show a muted line under the control: "<name> is not installed; using New Computer Modern." Do not change the saved name.
7. **Docs.** Update `docs/ROADMAP.md` (row 14c) to say task 064 delivers the text and math fonts.
8. **Math font.** LaTeX labels are typeset by Typst in a math font chosen in the same Circuit settings tab, under the text font. The bundled math fonts are New Computer Modern Math (the default, the same file as before), TeX Gyre Termes Math (Times-style, GUST Font License) and STIX Two Math (SIL OFL 1.1). Only bundled math fonts are offered. `CircuitDocument` stores `math_font` beside `text_font`, and `Circuit::set_math_font` is one undo step that recompiles every LaTeX label, including wire labels. The label cache is keyed on the family, so SVG, PNG, JPEG and PDF follow the choice because they use the compiled SVG. The project file stores a top-level `math_font` (absent loads the default, empty is rejected). A saved unknown name stays in the document, draws with the default and shows a muted notice. The Typst font book holds one math font per compile, and the family is named in a `#show math.equation` rule, because Typst looks the math face up by family name and otherwise finds only its own default.

Leave for other tasks: bundled bold or italic faces, per-gate fonts, font size changes, Quantikz export (it inherits the LaTeX document's fonts).

## Acceptance criteria

- [ ] A fresh project draws and exports figure text in New Computer Modern (`NewComputerModern10`), on a machine without any of the bundled fonts installed.
- [ ] A PDF exported with the default font embeds New Computer Modern and no `SF`/system UI face (assert on the embedded font names in a test).
- [ ] The bundled set is listed under a "Bundled" header first, in table order, with plain labels; each family name resolves in fontdb (tested). Installed families follow under a "System" header.
- [ ] A math font can be chosen from the Circuit settings tab (New Computer Modern Math by default, TeX Gyre Termes Math, STIX Two Math). Changing it is one undo step, recompiles every LaTeX label, and the saved choice round-trips. Two different math fonts produce different SVG for the same label, and the default output is unchanged (tested).
- [ ] A non-default bundled font (TeX Gyre Heros) changes the SVG, PNG and PDF output (tested).
- [ ] The bundled fonts are New Computer Modern, New Computer Modern Sans, TeX Gyre Heros, TeX Gyre Termes, TeX Gyre Pagella and Inter; their licences are GUST (the New Computer Modern and TeX Gyre fonts) and SIL OFL 1.1 (Inter), recorded in `THIRD_PARTY_FONTS.md`.
- [ ] The text font can be changed to any installed family from the Circuit settings tab; the canvas, SVG, PNG, JPEG and PDF all follow it, and label widths on the canvas match the export.
- [ ] The choice round-trips through save and open; older project files open with the default family.
- [ ] A project that names an uninstalled family opens, shows the fallback line, exports with the default family and keeps the saved name.
- [ ] Editing the font is a single undo step.
- [ ] `THIRD_PARTY_FONTS.md` lists every bundled font with its licence.
- [ ] Existing SVG/Quantikz/PDF/project tests still pass; the known failure `quantikz_export::tests::compiles_with_pdflatex_when_available` is unchanged.

## Verification

From the worktree root:

```bash
cargo test --locked < /dev/null
git diff --check main...HEAD
```

Expected: all tests pass except the known pdflatex test. Manual check on a Mac: open the app, confirm gate labels render in New Computer Modern, change the font to a system family and confirm the canvas and an exported SVG and PDF follow it, then reopen the saved file.

## Risks and implementation notes

- GPUI font registration: confirm the exact `add_fonts` signature in the pinned `gpui-pre` 0.3.9 before relying on it. If `TextStyle` cannot name a registered family by string, report this rather than working around it with a hack.
- Text widths feed layout, so any mismatch between the family measured by GPUI and the family rendered by resvg shows up as clipped or loose labels. The SVG already uses `textLength` to pin widths; keep that.
- The fontdb in `src/figure_export.rs` currently removes placeholder faces and sets a sans-serif fallback. Keep that logic working with the bundled fonts added.
- Binary size grows by about 3.5 MB: about 2.1 MB for the text fonts and about 1.4 MB for the math fonts (Termes Math 532 KB, STIX Two Math 838 KB). The font data added by this branch is Inter 605 KB, New Computer Modern 586 KB, New Computer Modern Sans 460 KB, TeX Gyre Heros 134 KB, TeX Gyre Termes 141 KB and TeX Gyre Pagella 218 KB.
- SVG files name the font but do not embed it, so on machines without the font a viewer uses the generic serif or sans-serif fallback. PNG, JPEG and PDF are unaffected. Embedding or outlining is a possible follow-up.
- Inter ships under OFL 1.1; New Computer Modern and TeX Gyre under the GUST Font License. Keep each licence file next to its fonts and do not rename the fonts.
