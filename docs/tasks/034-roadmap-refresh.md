# Task 034 — Refresh roadmap for completed first-milestone tasks

## Goal and context

The roadmap still presents the Bell-circuit milestone as active and lists save/reopen and undo/redo as future rows, although they are merged. [Issue 34](https://github.com/AdamSmith-physics/QCDesigner/issues/34)

## Scope

Documentation only. Mark tasks 1–5 and rows 6–7 as delivered with their pull requests, replace the active milestone with the standard single-qubit palette (row 8), and note that the live-bounds comparison for SVG export remains a manual check. Close issue #14, whose work merged earlier.

## Acceptance criteria

- [ ] The roadmap states that the Bell-circuit milestone is complete and names the new active milestone.
- [ ] Tasks 1–5 and rows 6–7 link their merged pull requests and no longer read as future work.
- [ ] No product decision in the roadmap changes.
- [ ] Issue #14 is closed with a comment pointing to its merged pull request.

## Verification

Run `git diff --check` and check each link in the diff resolves to the intended pull request or issue.

## Risks and implementation notes

Keep the reference circuits section, which still guides regression cases.
