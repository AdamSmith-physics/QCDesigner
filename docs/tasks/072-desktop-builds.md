# Task 072 — Build and package desktop downloads

## Goal and context

Produce downloadable QCDesigner builds for macOS, Windows and Linux, following the [desktop distribution notes](../ROADMAP.md#desktop-distribution-notes). Today the app is only built by hand on the owner's Mac. Fonts and icons are embedded in the binary, so each package needs only the executable plus its documentation. [Issue #72](https://github.com/AdamSmith-physics/QCDesigner/issues/72)

## Scope

- A GitHub Actions workflow with three native jobs: macOS ARM64 (`macos-latest`), Windows x64 MSVC (`windows-latest`) and Ubuntu 24.04 x64 (`ubuntu-24.04`). Each job runs `cargo build --release --locked` and `cargo test --locked`, then packages and uploads an artifact. The workflow runs on pull requests that touch code or the workflow, and by manual dispatch. It never publishes a release.
- Packaging scripts under `scripts/` so each package can also be built locally: a macOS DMG (ad-hoc signed `QCDesigner.app` plus an `Applications` symlink, via `cargo-bundle` at a pinned version), a Windows ZIP and a Linux tar.gz. Each package carries `LICENSE`, `THIRD_PARTY_FONTS.md` and a short README with the platform's first-run warning (Gatekeeper, SmartScreen).
- A SHA-256 checksum file and a build-metadata file (commit, Rust version, date, runner OS) per artifact.
- Linux build dependencies installed in the job; document the runtime libraries the tar.gz needs.
- A short "Download and run" section in `README.md`, clearly marked as unverified until tested on real desktops.
- Update roadmap row 15 to point at this task.

Out of scope: publishing a GitHub release or tag, Developer ID signing and notarisation, an app icon, other architectures, and fixing platform behaviour found later (raise issues instead). Do not change application code unless a build fails without it, and report any such change. The one approved exception is the Windows GUI-subsystem attribute in `src/main.rs`, which stops release builds opening a console window.

## Acceptance criteria

- [ ] The macOS DMG can be built locally with the script; mounting it shows `QCDesigner.app` beside an `Applications` link, and the copied app launches.
- [ ] The workflow file is valid YAML (checked with a linter such as `actionlint` if available) and every job uploads its package, checksum and metadata.
- [ ] No workflow step publishes a release, pushes a tag or uses secrets.
- [ ] Pinned versions: Rust toolchain, `cargo-bundle`, and the actions used.
- [ ] README and roadmap say that Windows and Linux packages are untested until the owner reports desktop results.

## Verification

From the task worktree: `cargo build --release --locked < /dev/null`, `cargo test --locked < /dev/null` (the suite should pass), run the macOS packaging script and inspect the DMG, and `git diff --check main...HEAD`. The Windows and Linux jobs are verified by the orchestrator running the workflow on the pushed branch and reading the logs.

## Risks and implementation notes

GPUI needs system libraries on Linux (for example Wayland, X11/xcb, xkbcommon, Vulkan, fontconfig, freetype) and a GPU or software Vulkan on desktops; CI can build and run unit tests but cannot launch the window. On Windows, `rust-embed` and fonts are embedded, so no extra DLLs are expected; confirm from the build. Keep the package contents honest: a built package is not a verified release.
