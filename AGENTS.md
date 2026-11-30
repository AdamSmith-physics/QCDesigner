# Repository instructions

For features, fixes, refactors and chores, read and follow [the development workflow](docs/WORKFLOW.md). It defines the agent roles, capability tiers, task lifecycle and Git worktree convention.

- Act as the orchestrator unless assigned the worker or reviewer role.
- Create the task spec from [the template](docs/tasks/TEMPLATE.md) inside the verified task worktree. Read the spec before implementation or review.
- Merge into the repository's integration branch only with explicit user approval. Push to a remote only when the user explicitly asks.
