# Task 095 — Deploy the web build to the public Pages repo

Issue: #95

## Goal and context

The source repository is private. The web build is published from a separate public repository, `QC-Designer/qc-designer.github.io`, which serves GitHub Pages (a Free organisation can only use Pages from public repositories). Publishing makes the app public, so it must stay switched off until the owner turns it on.

## Scope

- Add a `deploy` job to `.github/workflows/web.yml` that downloads the built bundle and force-pushes it as a single commit to `main` of the Pages repo using an SSH deploy key held in the secret `PAGES_DEPLOY_KEY`.
- The job runs only on pushes to `main` and only when the repository variable `DEPLOY_WEB` is `true`; pull requests never reach it or any secret.
- Optional repository variable `PAGES_CNAME` writes a `CNAME` file for a custom domain.
- Not in scope: creating the deploy key, setting secrets or variables, enabling Pages or buying a domain (owner decisions, done after merge).

## Acceptance criteria

- [ ] With `DEPLOY_WEB` unset, the workflow behaves as before (build and upload artifact only); the deploy job is skipped.
- [ ] The workflow file is valid and the deploy job cannot run for pull requests.
- [ ] The publish step uses no third-party actions and only the secret named above.

## Verification

- `python3 -c "import yaml; yaml.safe_load(open('.github/workflows/web.yml'))"` and the PR's CI runs (deploy job skipped).
- After the owner enables it: push to main, confirm the Pages repo receives one commit and the site loads.

## Risks and implementation notes

- The wasm file is about 70 MB raw; GitHub warns above 50 MB per file and rejects above 100 MB. Size reduction is a follow-up.
- Force-pushing replaces history in the public repo on every deploy, by design.

## Owner steps after merge (reviewer hardening)

- Create the GitHub environment `github-pages` in the QCDesigner repo, restrict it to the `main` branch, and store `PAGES_DEPLOY_KEY` as an **environment** secret (not a repository secret). Keep "Send secrets to workflows from fork pull requests" off.
- The deploy key on the Pages repo needs write access; its `main` must not block force pushes.
- Known and accepted: the `web` job uses unpinned third-party actions (`dtolnay/rust-toolchain@master`, `Swatinem/rust-cache@v2`) that could tamper with the published bundle but cannot reach the key. Pinning them to commit SHAs is a follow-up.
