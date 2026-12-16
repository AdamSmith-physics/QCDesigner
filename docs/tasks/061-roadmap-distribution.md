# Task 061 — Roadmap: desktop builds and web app

## Goal and context

Record the plan to ship macOS, Windows and Linux builds and, as one of the last tasks, a web app hosted through GitHub Pages. [Issue #61](https://github.com/AdamSmith-physics/QCDesigner/issues/61)

## Scope

Add two rows to `docs/ROADMAP.md` after item 14. Documentation only; no code changes.

## Acceptance criteria

- [ ] The roadmap lists desktop builds for macOS, Windows and Linux (item 15) and a GitHub Pages web app marked as one of the last tasks (item 16), each linking issue #61.
- [ ] The web item states its main dependencies and risks: GPUI web support, bundled fonts, browser file handling and export without native libraries.
- [ ] The table still renders and no other roadmap text changes.

## Verification

`git diff main...HEAD` shows only the two new rows and this spec; `git diff --check main...HEAD` is clean.

## Risks and implementation notes

Item numbers 15 and 16 follow the existing table. Other open branches also edit the roadmap, so keep this change to these two rows to avoid conflicts.
