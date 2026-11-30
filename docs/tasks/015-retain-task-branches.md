# Task 015 — Keep task branches on GitHub

## Goal and context

Provide a lasting GitHub branch and pull request for each task. [Issue 15](https://github.com/AdamSmith-physics/QCDesigner/issues/15)

## Scope

Update the repository instructions and development workflow.

## Acceptance criteria

- The orchestrator publishes task branches and opens issue-linked PRs by default.
- Merge requires explicit approval of the reviewed commit.
- After merge, retain or restore the reviewed remote branch and clean up the local branch and worktree.

## Verification

Read both guidance files for consistency and run `git diff --check`.

## Risks and implementation notes

GitHub may automatically delete a merged branch. Verify branch retention without overwriting concurrent changes.
