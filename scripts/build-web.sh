#!/bin/bash
# Web build. Output goes to $1 (default: target/web).
# Needs nightly-2026-10-31 with the wasm32 target and wasm-bindgen-cli 0.2.130 on PATH.
# Uses the size-tuned `web-release` profile. If wasm-opt (binaryen) is on PATH it shrinks the wasm further.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="${1:-target/web}"
cargo +nightly-2026-10-31 build --profile web-release --locked --target wasm32-unknown-unknown
rm -rf "$OUT"; mkdir -p "$OUT/pkg" "$OUT/assets"
wasm-bindgen target/wasm32-unknown-unknown/web-release/QCDesigner.wasm --out-dir "$OUT/pkg" --target web --no-typescript
if command -v wasm-opt >/dev/null 2>&1; then
  wasm-opt -Oz --enable-bulk-memory --enable-sign-ext --enable-nontrapping-float-to-int --enable-mutable-globals --enable-simd --enable-reference-types --enable-multivalue "$OUT/pkg/QCDesigner_bg.wasm" -o "$OUT/pkg/QCDesigner_bg.wasm.opt"
  mv "$OUT/pkg/QCDesigner_bg.wasm.opt" "$OUT/pkg/QCDesigner_bg.wasm"
else
  echo "wasm-opt not found; skipping the extra size pass (install binaryen to enable it)" >&2
fi
cp web/index.html web/favicon.ico web/icon-192.png web/icon-512.png web/apple-touch-icon.png web/manifest.webmanifest "$OUT/"
# Icons are fetched at runtime from ./assets/icons/*.svg. The crate version comes from Cargo.lock.
ICONS_VERSION="$(awk '/^name = "gpui-kit-assets"$/{getline; gsub(/[^0-9.]/,"",$0); print; exit}' Cargo.lock)"
ICONS_DIR="$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/gpui-kit-assets-"$ICONS_VERSION" 2>/dev/null | head -1 || true)"
if [ -z "$ICONS_DIR" ]; then
  echo "gpui-kit-assets $ICONS_VERSION not found in the cargo registry" >&2
  exit 1
fi
cp -R "$ICONS_DIR/assets/icons" "$OUT/assets/icons"
# Licence notices must travel with the bundle: the font is compiled into the wasm, the icons are copied.
mkdir -p "$OUT/licenses"
cp LICENSE THIRD_PARTY_FONTS.md "$OUT/licenses/"
cp web/fonts/OFL.txt "$OUT/licenses/IBMPlexSans-OFL.txt"
cp "$ICONS_DIR/LICENSE-LUCIDE" "$OUT/licenses/"
