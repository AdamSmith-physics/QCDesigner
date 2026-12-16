# QCDesigner
Multiplatform app for designing and exporting quantum circuit diagrams


## Download and run

> **Unverified.** The packages below are built by CI and by local scripts (task 072), but they have not yet been tested on real desktops. Windows and Linux packages stay untested until the owner reports desktop results.

Each download includes a `.sha256` checksum, a `.build-info.txt` file (commit, toolchain, runner) and a `README-FIRST-RUN.txt`.

- **macOS (Apple Silicon):** open the `.dmg` and drag `QCDesigner.app` to Applications. The app is ad-hoc signed and not notarised, so Gatekeeper may block the first launch. Use System Settings → Privacy & Security → Open Anyway.
- **Windows (x64):** extract the `.zip` and run `QCDesigner.exe`. The file is not code-signed, so SmartScreen may warn; choose More info → Run anyway.
- **Linux (x86_64):** extract the `.tar.gz` and run `./QCDesigner`. Needs a Vulkan or OpenGL-capable driver and the Wayland or X11 libraries present on a typical desktop. It is built on Ubuntu 24.04, so older distributions may not start it.

Until a release is published, the packages are downloads on the "Desktop builds" run page (Actions tab; needs a GitHub sign-in, expires after 90 days, arrives wrapped in a zip).

Build the packages locally with `scripts/package-macos.sh`, `scripts/package-windows.ps1` or `scripts/package-linux.sh`; outputs go to `dist/`.

## Resources 

- [Rust "The Book"](https://doc.rust-lang.org/book/)
- [Zed Repo](https://github.com/zed-industries/zed/tree/main/crates/gpui)
- [GPUI Book](https://matinaniss.github.io/gpui-book/introduction.html)
- [0xshadow blog](https://blog.0xshadow.dev/posts/learning-gpui/gpui-todo-app/)
- [GPUI-Component](https://github.com/longbridge/gpui-component/tree/main)
- [GPUI Examples](https://github.com/zed-industries/awesome-gpui)

## AI use

Artificial intelligence tools were used in this project. Specifically, I made use of Large Language Models (LLMs) and LLM powered coding agents. These were use for three main reasons:
1. I am new to the Rust programming language, and these tools are have aided in speeding up the learning process. 
2. I used the GPUI crate for the app GUI. This is in beta and embedded in the codebase for the zed code editor. As such, it is currently very sparsely documented. I include **[add above]** above the existing references that I have used. Otherwise, the use of LLM powered agents has been extremely powerful in learning how GPUI works in absence of detailed documentation!
3. For repetitive and tedius coding tasks, as well as debugging GPUI implementation issues. This also includes tidying code, and adding consistent commenting and formating. This has helped speed up development. 

I have made use of the following resources:
- Gemini Pro --- mainly for the learning how to use Rust and GPUI properly.
- Zed agent and OpenCode powered by `qwen3.6:27b-coding-mxfp8` via Ollama locally --- main coding agent for tedius coding tasks and debugging assistance.
- Zed agent powered by Claude Sonnet 5 via GitHub copilot --- for more challenging debugging of code.