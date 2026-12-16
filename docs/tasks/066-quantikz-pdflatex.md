# Task 066 — Fix Quantikz export compilation

## Goal and context

Users can compile exported circuit diagrams in a LaTeX document with Quantikz. On main, the existing pdfLaTeX integration test fails with “Missing $ inserted” at the end of the Quantikz environment. [Issue #66](https://github.com/AdamSmith-physics/QCDesigner/issues/66)

## Scope

Isolate the invalid output and correct the Quantikz exporter. Preserve the existing export behavior for supported circuits and label types. Add focused coverage if the existing tests do not pin down the invalid output.

## Acceptance criteria

- [ ] The representative circuit in the existing integration test compiles with pdfLaTeX and Quantikz installed.
- [ ] The generated LaTeX preserves the intended labels and operations, including plain-text and math labels where applicable.
- [ ] The full Rust test suite passes with the LaTeX tools available.

## Verification

From the task worktree, run `cargo test --locked --offline quantikz_export::tests::compiles_with_pdflatex_when_available -- --nocapture < /dev/null`, `cargo test --locked --offline < /dev/null`, and `git diff --check main...HEAD`. Confirm the targeted test executes with a working `pdflatex` and `quantikz.sty`, and that the full suite and diff check pass.

## Risks and implementation notes

Quantikz commands can interpret labels in text or math mode. Confirm the relevant command’s behavior with the installed package and keep the change specific to the contexts that require it.
