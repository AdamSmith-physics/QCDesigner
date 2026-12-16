# Task 070 — Desktop distribution notes

## Goal and context

Make roadmap item 15 actionable when desktop packaging resumes. The owner wants to avoid Apple Developer Program enrolment and installers. [Issue #70](https://github.com/AdamSmith-physics/QCDesigner/issues/70)

## Scope

Document the decisions and a recommended build and test plan in the roadmap or a linked note. Leave implementation and publication for later.

## Acceptance criteria

- [ ] Define the download formats as a drag-and-drop macOS DMG, Windows ZIP, and Linux tar.gz, including local ad-hoc signing and downloaded app warnings.
- [ ] Explain native CI, Mac cross-build options and real desktop checks.
- [ ] Name exactly what the owner must provide now and later, distinguishing optional inputs and proposed defaults.

## Verification

Read the rendered structure and check links, scope and consistency with the repository. Run `git diff --check main...HEAD`.

## Risks and implementation notes

Keep the distinction between a planned package and a verified release clear. Avoid assuming a trusted signature or universal Linux compatibility.
