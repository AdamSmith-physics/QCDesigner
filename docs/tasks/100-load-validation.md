# Task 100 — Validate project files on load; test circuit-name logic

## Goal and context

Follow-ups L3/L4 from the review of PR #98 (editable circuit name). [Issue #100](https://github.com/AdamSmith-physics/QCDesigner/issues/100)

## Scope

- L3: in `src/project_file.rs`, reject on load a circuit name (and, if cheap and consistent, other free-text labels) that contains control characters other than none allowed, or exceeds a sane length cap (say 200 chars). Use the existing error style; add tests with crafted files. Do not bump the project version and do not break the golden files.
- L4: add tests for `Circuit::set_name` being exactly one undo step (and redo), no-op when unchanged, and extract the title-field commit/restore rules into a small pure function if that makes them testable without a window; test it.
- Also make `file_names.rs` tests cover the stem rules already added; do not change behaviour.

## Acceptance criteria

- [ ] Loading a file whose name contains a control character or exceeds the cap fails with a clear error; valid files and all goldens still load unchanged.
- [ ] New tests cover undo/redo of set_name and the extracted commit logic.
- [ ] `cargo +1.100.1 test --release --locked` passes; `cargo +nightly-2026-10-31 check --locked --target wasm32-unknown-unknown` passes.

## Verification

Run cargo with `--locked` and `< /dev/null`. Native toolchain 1.100.1.

## Risks and implementation notes

Keep the change small. Do not touch the export or web code.
