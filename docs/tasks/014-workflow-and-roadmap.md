# Task 014 — Track the development workflow and project roadmap

## Goal and context

Make the existing workflow available in future task worktrees and give contributors a living reference for developing QCDesigner as a research figure editor. The first product milestone is to build a Bell circuit and export a standalone SVG. [GitHub issue 14](https://github.com/AdamSmith-physics/QCDesigner/issues/14)

## Scope

Track the existing agent instructions, workflow, and task template. Add this spec and the [project roadmap](../ROADMAP.md). Application changes belong to later issues.

## Acceptance criteria

- [ ] The three workflow drafts match the original files byte for byte.
- [ ] The roadmap records cell-first placement, automatic legal operands, selection and inspection, and the full-span collision rule.
- [ ] The first milestone covers H and CNOT and a new Rust SVG exporter sharing layout and label measurements with the on-screen diagram. Verification includes opening the actual exported file.
- [ ] The roadmap records the agreed order of work, gate families, wire and measurement features, optional exporters, and how to update priorities as work proceeds.
- [ ] The task commit contains precisely the five intended Markdown files. All local Markdown links added in these files resolve.

## Verification

From the task worktree, compare each draft to the canonical checkout with `cmp`. Inspect the staged diff, run `git diff --cached --check`, and verify each local Markdown link target exists relative to its source. Compare the roadmap against the agreed milestones. After committing, run `git diff --check main...HEAD`, `git diff --name-only main...HEAD`, and `git status --short --untracked-files=all`. This documentation task requires no application build.

## Risks and implementation notes

The canonical checkout has the original drafts as untracked files. Preserve them throughout review and verify their contents again before integration. Obtain explicit approval for the reviewed commit before merging into main.
