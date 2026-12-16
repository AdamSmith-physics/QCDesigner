# QCDesigner development roadmap

**Measurement feedback.** Task 068 lets a single-qubit gate run when an earlier routed measurement returns 1. The inspector, canvas, SVG and Quantikz show the condition. Project version 10 introduced saved conditions, and version 11 also stores optional result and condition labels. [Issue #68](https://github.com/AdamSmith-physics/QCDesigner/issues/68)

**Parallel export work.** PNG, JPEG and PDF use the existing SVG figure as their source. [Issue #57](https://github.com/AdamSmith-physics/QCDesigner/issues/57) [Issue #60](https://github.com/AdamSmith-physics/QCDesigner/issues/60)

Keep one milestone active. When implementation or user feedback changes a product decision or priority, update this roadmap in the branch that makes the change. The order below guides scheduling. Assign the actual issue and task numbers and write a detailed spec as each task begins. Use one issue, task branch, worker, and independent reviewer per main change. [Development workflow](WORKFLOW.md)

## Placement and inspection

- Click an empty cell to mark it, then choose a gate from the bottom palette. Select the new gate and open its properties in the right panel immediately. Clicking any part of an existing gate selects it. Circuit-wide settings have their own tab.
- For controlled gates, assign the clicked wire to the first control. Fill the remaining roles with the nearest legal wires in that column, preferring the wire below on a tie. Show named operand fields in the inspector and offer a control/target swap for CNOT.
- Reserve every cell from the top to the bottom of a gate, including any wires crossed by its connector. Gates can share a column when their spans are disjoint. Disable a palette entry and explain why when no legal placement exists. Reject an invalid reassignment while preserving the existing gate.

## Tasks for the first figure

1. **Track the workflow and roadmap.** *Done.* Preserve the repository instructions, development workflow, and task template so future worktrees inherit them. [Bootstrap issue](https://github.com/AdamSmith-physics/QCDesigner/issues/14)
2. **Separate the circuit document from editor state.** *Done, [PR #18](https://github.com/AdamSmith-physics/QCDesigner/pull/18).* Store stable gate IDs, typed operations, columns, ordered operands, labels, and figure settings in the document. Keep selection and GPUI's compiled-label cache in the editor. Verify placement, removal, and validation without a window, and preserve plain-text and LaTeX label rendering.
3. **Implement cell-first placement for H and a custom single-qubit gate.** *Done, [PR #20](https://github.com/AdamSmith-physics/QCDesigner/pull/20).* Support the palette-to-inspector flow, editing a custom U label, switching selection, and deleting the selected gate. Prevent a grid resize from silently hiding an operation.
4. **Add CNOT placement, drawing, and inspection.** *Done, [PR #23](https://github.com/AdamSmith-physics/QCDesigner/pull/23).* Draw its control dot, connector, and target, with hit regions that all select the same gate. Allow changes to either operand, including reversing their order. Introduce shared Rust layout calculations for wire centers, column widths, gate bounds, and hit regions, taking label sizes as input. In the editor, the CNOT is a single spanning element inside the existing flex grid.
5. **Implement native SVG export.** *Done, [PR #28](https://github.com/AdamSmith-physics/QCDesigner/pull/28); comparing the layout with GPUI's resolved flex bounds remains a manual check.* Connect the Export button to a Rust writer that produces a standalone vector figure. Use the shared layout geometry, label measurements (plain text measured with GPUI's text system, LaTeX from the compiled label), and figure settings so wide labels, strokes, symbols, and spacing match the editor. Verify that the layout matches the editor's flex grid, for example against GPUI's resolved bounds. Crop unused outer columns, retain intentional gaps between operations, and omit selection highlights and editing controls.

## Ordered follow-up work

Each row is one issue. Deliver each new gate family with its inspector, canvas drawing, and SVG output.

| Order | Change | Acceptance |
| --- | --- | --- |
| 6 (done, [PR #30](https://github.com/AdamSmith-physics/QCDesigner/pull/30)) | Save and reopen editable projects | File → Save and Open round-trip a versioned document with gate roles, labels, grid dimensions, and figure settings. Reopening reproduces the same figure. |
| 7 (done, [PR #32](https://github.com/AdamSmith-physics/QCDesigner/pull/32)) | Undo and redo | Each placement, deletion, committed property edit, or resize takes one undo step. Restore or retain a valid selection. |
| 8 (done, [PR #37](https://github.com/AdamSmith-physics/QCDesigner/pull/37)) | Standard single-qubit palette | Add I, X, Y, Z, S, S†, T, T†, Rx, Ry, and Rz alongside H and the custom gate. Fixed gates such as H, X and S are custom single-qubit gates with preset, editable labels. Rx, Ry and Rz are presets whose LaTeX label (for example `R_x(\theta)`) carries the angle; there is no separate angle field, and rotation labels use LaTeX commands such as `\pi/2` rather than Unicode symbols. Exporters that need numeric angles come later. |
| 9 (done: [PR #38](https://github.com/AdamSmith-physics/QCDesigner/pull/38), [PR #40](https://github.com/AdamSmith-physics/QCDesigner/pull/40), [PR #42](https://github.com/AdamSmith-physics/QCDesigner/pull/42)) | Controlled and exchange gates | Generalize CNOT to multiple controls and targets, including Toffoli as two controls and one target ([#24](https://github.com/AdamSmith-physics/QCDesigner/issues/24)). Add CZ, SWAP, and controlled phase in follow-up issues using the existing span rules, and expose the controlled-phase angle. CZ stays a dedicated gate type in the controlled/exchange row for now; consider later a combined CNOT/CZ controlled-X form that allows no targets or no controls, equivalent to CZ. |
| 10 (done: interaction rotations in task 043; general blocks in task 045) | Interaction rotations and general blocks | RXX, RYY, and RZZ have editable angles. Labeled blocks span any connected set of two or more wires, with skipped wires allowed. |
| 11 (done: task 047) | Wire labels and initial states | Allow plain-text and math labels per wire, including initial states. Account for their measured width on the canvas and in exports. |
| 12 (done: task 049; result routing done in task 052; [#51](https://github.com/AdamSmith-physics/QCDesigner/issues/51) is an open idea) | Measurement and classical wires | Draw measurement symbols and whole classical wires. Allow a wire to become classical after a measurement while preserving its earlier appearance. |
| 13 (done, [PR #54](https://github.com/AdamSmith-physics/QCDesigner/pull/54)) | Quantikz export | Generate an editable LaTeX quantikz environment for the supported gates, wire labels, and measurements. Compile representative output. [Quantikz package](https://ctan.org/pkg/quantikz) |
| 14 (done: task 068) | Measurement feedback | Show a later single-qubit gate conditioned on a routed measurement result of 1. Measurements and conditions can share a classical wire across columns. Edit optional labels beside the result and control endpoints on the canvas, with SVG and Quantikz export. |
| 14a (later) | Measurement ends the quantum wire | Add an option for a measurement to end the quantum wire, so a new quantum wire can start after it on the same row. Today a classical-output meter turns the rest of the wire classical. Needs a spec for the wire's lifetime in the canvas, SVG, Quantikz and project file. |
| 14b (later) | Wire-end quantum/classical toggle | Add a button at the end of each wire that switches it between quantum and classical more easily than the wire settings tab, respecting the existing blocking rules. |
| 14c | Bundled open fonts | Task 064 bundles New Computer Modern (LaTeX default serif, the default figure font), New Computer Modern Sans, TeX Gyre Heros, Termes and Pagella, and Inter, makes them selectable, and allows system-installed fonts. It also makes the LaTeX math font selectable (New Computer Modern Math, TeX Gyre Termes Math or STIX Two Math), so task 065 is not needed. Removes the SF font from PDF output and is needed by the web build. [Issue #64](https://github.com/AdamSmith-physics/QCDesigner/issues/64) |
| 15 | Desktop builds | Build and package the editor for macOS, Windows and Linux, checking fonts, the save sheet and the LaTeX label renderer on each. [Issue #61](https://github.com/AdamSmith-physics/QCDesigner/issues/61). See the [desktop distribution notes](#desktop-distribution-notes). |
| 16 (one of the last tasks) | Web app on GitHub Pages | Compile the editor to WebAssembly and host it through GitHub Pages. Start with a feasibility check, since it depends on GPUI's web support: bundled fonts instead of system fonts, browser file open and download instead of native dialogs, and LaTeX labels and PDF, PNG and JPEG export working without native libraries. [Issue #61](https://github.com/AdamSmith-physics/QCDesigner/issues/61) |

**Theming.** All editor UI follows light and dark mode, while the circuit canvas keeps a white figure background ([#25](https://github.com/AdamSmith-physics/QCDesigner/issues/25)). New UI should use theme colours rather than hard-coded ones.

**Optional exporters.** Add standalone TikZ for papers that need figures without the Quantikz dependency. For executable circuits, prioritize OpenQASM 3, followed by Qiskit Python if direct scripts are useful. Report the specific operation that prevents translation, such as a labeled custom block with no mathematical definition. [OpenQASM specification](https://openqasm.com/)

## Desktop distribution notes

These are packaging notes for when task 15 resumes, not a release claim. The proposed default is three native GitHub Actions runners: macOS ARM64, Windows x64 MSVC, and Ubuntu 24.04 x64. Test the resulting artifacts on real desktops before calling a platform supported.

- **macOS:** use pinned [`cargo-bundle`](https://github.com/cargo-bins/cargo-bundle) metadata for the `.app` identifier and bundle settings, then produce a `.app.zip` with `ditto --keepParent`. With no Apple Developer account, use ad-hoc signing (`codesign --force --sign -`); sign the app's code/resources deliberately and avoid `--deep`. A downloaded ad-hoc app may trigger Gatekeeper; “Open Anyway” is appropriate only for a trusted, expected download. Do not recommend blanket `xattr` clearing. Optional later work includes an Apple Silicon/Rosetta check, or a macOS [container](https://github.com/apple/container) build where practical.
- **Windows:** package an x64 MSVC ZIP containing the executable and every required runtime DLL/resource (including bundled fonts and LaTeX assets). An unsigned download may show a SmartScreen warning; document the warning rather than implying trust or a verified installer.
- **Ubuntu:** package an x64 `.tar.gz`, document required runtime libraries, and validate on a clean Ubuntu 24.04 desktop. This is not a promise of compatibility with every Linux distribution.

CI should use native [GitHub Actions runners](https://docs.github.com/en/actions/using-github-hosted-runners/about-github-hosted-runners), build the pinned Rust toolchain, archive each platform artifact, and retain checksums and build metadata. Optional [cargo-xwin](https://github.com/rust-cross/cargo-xwin) can help Windows cross-build experiments, but native runners remain the default.

Before publication, check each artifact on a real desktop: bundled and system font selection, LaTeX label rendering, the save/open sheet, project round-trip, and SVG/PDF/PNG/JPEG/Quantikz export. Record failures by platform; a package is planned until these checks pass.

**Owner inputs.** Nothing is needed now to keep the task on the roadmap. Later, the owner must choose the version/tag and publication location and provide access to a tester or physical machine for each claimed platform. Optional inputs are an app icon, additional target architectures (such as macOS Intel or Windows ARM), and a decision to publish checksums or a signed release. No Apple account, installer, or installer-signing certificate is assumed by these defaults.

## Reference circuits and verification

For the first milestone, build the Bell circuit through the UI, swap the CNOT operands in the inspector, then restore the first wire as control. Export with the CNOT selected. Open the SVG independently and compare the gate positions, control and target, wire spacing, and label placement with the canvas. Check that only the figure appears in the exported file.

Keep the Bell circuit and its reversed-CNOT variant as regression cases. Add a blocked nonadjacent CNOT, a parameterized gate, a wide math label, and a measured circuit as those features land. Reuse these examples for Rust model tests, SVG geometry checks, project round trips, and compiled Quantikz checks.
