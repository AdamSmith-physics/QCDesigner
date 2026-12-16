#!/bin/bash
# Experimental web build (spike 086). Output goes to $1 (default: target/web).
# Needs nightly-2026-10-31 with the wasm32 target and wasm-bindgen-cli 0.2.130 on PATH.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="${1:-target/web}"
cargo +nightly-2026-10-31 build --release --locked --target wasm32-unknown-unknown
rm -rf "$OUT"; mkdir -p "$OUT/pkg" "$OUT/assets"
wasm-bindgen target/wasm32-unknown-unknown/release/QCDesigner.wasm --out-dir "$OUT/pkg" --target web --no-typescript
cp web/index.html "$OUT/"
# Icons are fetched at runtime from ./assets/icons/*.svg.
cp -R "$(ls -d ~/.cargo/registry/src/*/gpui-kit-assets-1.0.0 | head -1)/assets/icons" "$OUT/assets/icons"
