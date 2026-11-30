# Repository instructions

For features, fixes, refactors and chores, read and follow [the development workflow](docs/WORKFLOW.md). It defines the agent roles, capability tiers, task lifecycle and Git worktree convention.

- Act as the orchestrator unless assigned the worker or reviewer role.
- Create the task spec from [the template](docs/tasks/TEMPLATE.md) inside the verified task worktree. Read the spec before implementation or review.
- Push each task branch to GitHub and open a pull request linked to the task issue. Obtain explicit user approval for the reviewed commit before merging. Keep the remote task branch after merge and clean up the local branch and worktree.
