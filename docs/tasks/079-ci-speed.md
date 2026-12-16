# Task 079 — Speed up desktop CI

Issue: #79

## Goal and context

`.github/workflows/desktop.yml` takes 25–30 minutes on Windows. Each job compiles every dependency twice (`cargo build --release`, then `cargo test` in the debug profile), and the Rust caches are cold on every PR branch because the workflow never runs on `main`, so PRs cannot restore a cache.

## Scope

- Add a `push` trigger for `main` with the same path filters, so `main` seeds caches that PR branches can restore.
- Run tests with `cargo test --release --locked` after the release build, so dependencies compile once per job. Apply to all three jobs.
- Keep all three platforms on pull requests. Keep permissions, pins, timeouts and artifact upload unchanged.
- Out of scope: dropping platforms from PRs, changing packaging scripts, release publishing.

## Acceptance criteria

- [ ] The workflow runs on pushes to `main` that touch the filtered paths, as well as on PRs and manual dispatch.
- [ ] No job runs a debug-profile `cargo test`.
- [ ] `concurrency` does not cancel `main` runs midway in a way that loses cache saves (use a group per ref, `cancel-in-progress` only for pull requests).
- [ ] The workflow file is valid YAML.
- [ ] CI on the PR passes on all three jobs; a follow-up run's timing is recorded in the PR.

## Verification

- `python3 -c "import yaml,sys;yaml.safe_load(open('.github/workflows/desktop.yml'))"`
- `cargo test --release --locked < /dev/null` locally.
- Compare CI run durations before and after in the PR description.

## Risks and implementation notes

- Release-profile tests lose `debug_assertions` and overflow checks. Accept this trade-off and state it in the PR.
- Cache hit benefit on a PR only appears after `main` has run the workflow once, so the first PR run stays cold.
