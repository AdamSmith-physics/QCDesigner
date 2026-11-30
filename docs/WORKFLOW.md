# AI-assisted development workflow

Either Claude Code or Codex can orchestrate a task. Use one worker for implementation and a fresh reviewer for independent review. The orchestrator owns the task from setup through the user's merge decision.

## Prepare the worktree

1. Read the request, inspect the repository and identify its integration branch from the project guidance or the user's chosen target. The default branch is a useful starting point. Check the local branch exists and resolves to the intended starting commit.
2. Choose the next available task number from the task files, active branches and worktrees. Use a branch named `feature/NNN-short-description`, `fix/NNN-short-description`, `refactor/NNN-short-description`, or `chore/NNN-short-description`.
3. From the root of the canonical checkout, create the branch and its worktree together at `../.worktrees/<repo-name>/<NNN-short-description>`. Enter the new worktree and verify its path and branch.
4. **Only then write the task spec.** Copy `docs/tasks/TEMPLATE.md` to `docs/tasks/NNN-short-description.md` inside the task worktree. Document the scope, acceptance criteria and verification there. Keep the canonical checkout available for integration.

In a repository named `my-app` with integration branch `develop`, the following commands set up a task worktree. Run them from the canonical root.

```sh
git worktree add -b fix/042-help-example ../.worktrees/my-app/042-help-example develop
cd ../.worktrees/my-app/042-help-example
git rev-parse --show-toplevel
git branch --show-current
```

Check that the path ends in `.worktrees/my-app/042-help-example` and the branch is `fix/042-help-example`. Then copy the template to `docs/tasks/042-help-example.md` and fill it in.

## Choose worker and reviewer capability

Use a strong orchestrator. Select the least expensive worker comfortably able to implement and verify the task. Map the tiers to the models and reasoning controls actually available in the chosen tool.

| Tier | Typical work |
| --- | --- |
| 1 · Mechanical | Repetitive edits, exact renames, simple configuration changes |
| 2 · Bounded | Narrow bug fixes, small additions following an established pattern |
| 3 · Strong | Multi-file features, API changes, debugging with several plausible causes |
| 4 · Strongest | Architectural changes, authentication, risky migrations, concurrency |

Prefer a reviewer one tier above the worker. At the ceiling, give a fresh reviewer the strongest available setting and raise reasoning effort if available. Escalate ambiguous or unexpectedly risky work to the orchestrator, who can adjust scope, update the spec and select a stronger worker.

## Hand off the task

Use native delegation when available. To switch tools or delegate manually, open a fresh session in the same task worktree and send the appropriate prompt below. Replace each placeholder with its value, including the absolute worktree path. Project guidance and the task spec travel with the worktree.

### Worker

> You are the worker in `<absolute worktree>` on `<task branch>`, based on `<integration branch>`. Read `AGENTS.md`, `docs/WORKFLOW.md` and `<task spec path>`. Implement the acceptance criteria in scope and run `<verification commands or manual steps>`. Inspect your diff, commit the spec and intended changes on the task branch, and check for outstanding files. Return the branch, base, full commit ID, verification results and any concerns. Explicitly report the post-commit worktree status as clean or list the outstanding paths. Leave merging and pushing to the orchestrator.

Use `git status --short --untracked-files=all` to catch staged, unstaged and new files. Stage the intended paths and inspect `git diff --cached` before committing. Check status again afterwards. Every intended file must be in the submitted commit or its history. Preserve and report unrelated outstanding changes. Obtain the full commit ID with `git rev-parse HEAD`.

### Reviewer

> You are the independent reviewer in `<absolute worktree>`. Read `AGENTS.md`, `docs/WORKFLOW.md` and `<task spec path>`. Review the entire `git diff <integration branch>...<full commit ID>`, including the spec, implementation and tests. Check the acceptance criteria and `<verification commands or manual steps>`. Return findings by severity, with file locations, and identify the commit reviewed. Keep the review read-only.

Verify that the worktree HEAD matches the supplied commit and check for outstanding files before relying on a test run. If changes outside the reviewed commit affect the checks, report that limitation. Examine correctness, relevant security and data risks, compatibility, missing tests and unnecessary complexity. Distinguish blocking or important findings from minor or optional suggestions. Report explicitly when there are no findings.

## Resolve findings and integrate

1. The orchestrator evaluates findings and returns accepted issues to the worker. The worker fixes them, reruns verification and commits the fixes. Give the reviewer the new commit ID for another review of the full task diff.
2. Push the reviewed task branch to GitHub and open a pull request against the integration branch. Link its task issue in the description. For follow-up commits, update the same branch and pull request.
3. Present the pull request, reviewed commit, changes, check results, reviewer outcome and remaining risks. Ask for explicit user approval before merging into the integration branch.
4. After approval, confirm the pull request head still matches the reviewed commit. If it changed, return the new tip for verification and review before seeking approval. Merge the pull request using the reviewed commit as the expected head. Update the local integration branch and run integration checks.
5. Keep the remote task branch at the reviewed commit. If GitHub automatically deleted it, recreate it at that commit. If the branch points elsewhere, preserve it and report the discrepancy.
6. After successful integration, confirm the worktree has no outstanding work, then remove it from the canonical checkout with `git worktree remove <worktree>` and delete the merged local branch with `git branch -d <task-branch>`. Preserve uncommitted user work and report any cleanup conflict.

Never force-push, rewrite shared history or discard user work.
