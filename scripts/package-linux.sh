#!/usr/bin/env bash
# Build an x86_64 Linux tar.gz containing the QCDesigner executable, the
# licence files and a first-run README. Output goes to dist/ at the repository
# root. Run on Ubuntu 24.04 x86_64 (the CI runner) or a close equivalent.
#
# Build dependencies (Ubuntu/Debian) are listed in .github/workflows/desktop.yml.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

if [[ "$(uname -s)" != "Linux" ]]; then
  echo "error: this script must run on Linux" >&2
  exit 1
fi

for tool in cargo rustc sha256sum tar ldd; do
  command -v "$tool" >/dev/null || { echo "error: $tool not found" >&2; exit 1; }
done

APP_NAME="QCDesigner"
BIN_NAME="QCDesigner"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
ARCH="$(uname -m)"
if [[ "$ARCH" != "x86_64" ]]; then
  echo "error: expected x86_64, found $ARCH" >&2
  exit 1
fi

DIST="$REPO_ROOT/dist"
PKG_NAME="$APP_NAME-$VERSION-linux-x86_64"
STAGE="$DIST/linux-staging/$PKG_NAME"
ARCHIVE_NAME="$PKG_NAME.tar.gz"
ARCHIVE="$DIST/$ARCHIVE_NAME"
BINARY="$REPO_ROOT/target/release/$BIN_NAME"

echo "==> Building release binary (locked)"
cargo build --release --locked < /dev/null

if [[ ! -x "$BINARY" ]]; then
  echo "error: binary not found at $BINARY" >&2
  exit 1
fi

echo "==> Staging $PKG_NAME"
rm -rf "$DIST/linux-staging"
mkdir -p "$STAGE"
cp "$BINARY" "$STAGE/$BIN_NAME"
cp "$REPO_ROOT/LICENSE" "$REPO_ROOT/THIRD_PARTY_FONTS.md" "$STAGE/"
# Desktop entry and hicolor icons; copy them into ~/.local/share to integrate.
cp "$REPO_ROOT/assets/icon/linux/QCDesigner.desktop" "$STAGE/"
cp -R "$REPO_ROOT/assets/icon/linux/hicolor" "$STAGE/hicolor"

cat > "$STAGE/README-FIRST-RUN.txt" <<EOF
QCDesigner $VERSION (Linux x86_64) - first run

1. Extract the archive: tar -xzf $ARCHIVE_NAME
2. Run ./$BIN_NAME from the extracted folder. Make it executable first if needed:
   chmod +x $BIN_NAME
3. The fonts are built into the program, so no font installation is needed.
4. QCDesigner uses GPU rendering through Vulkan or OpenGL-capable drivers, and
   Wayland or X11 for the window. Install your distribution's Vulkan (or Mesa)
   driver and these libraries if the program fails to start: libwayland-client,
   libxkbcommon, libxkbcommon-x11, libxcb, libvulkan and libfontconfig (Debian
   and Ubuntu: libwayland-client0 libxkbcommon0 libxkbcommon-x11-0 libxcb1
   libvulkan1 libfontconfig1). The build metadata file lists only some of them.
   Running from a terminal shows the missing library.
   This build was made on Ubuntu 24.04 and needs a similarly recent glibc, so
   older distributions such as Ubuntu 22.04 may not start it.
5. Optional desktop integration: copy QCDesigner.desktop to
   ~/.local/share/applications/ and the hicolor folder to ~/.local/share/icons/,
   and set Exec in the .desktop file to the full path of the executable.
6. This build has not been tested on a real desktop yet. Report results to the
   project before relying on it.

Licence: LICENSE (MIT). Bundled font licences: THIRD_PARTY_FONTS.md.
EOF

echo "==> Creating $ARCHIVE_NAME"
mkdir -p "$DIST"
rm -f "$ARCHIVE"
tar -C "$DIST/linux-staging" -czf "$ARCHIVE" "$PKG_NAME"

echo "==> Writing checksum and build metadata"
(cd "$DIST" && sha256sum "$ARCHIVE_NAME" > "$ARCHIVE_NAME.sha256")
{
  echo "package: $APP_NAME $VERSION"
  echo "artifact: $ARCHIVE_NAME"
  echo "commit: $(git rev-parse HEAD 2>/dev/null || echo unknown)$(git diff --quiet HEAD -- 2>/dev/null || echo " (uncommitted changes)")"
  echo "rust: $(rustc --version)"
  echo "cargo: $(cargo --version)"
  echo "target: $(rustc -vV | sed -n 's/^host: //p')"
  echo "runner: $(. /etc/os-release && echo "$PRETTY_NAME") ($ARCH), kernel $(uname -r)"
  echo "built: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "runtime shared libraries (ldd):"
  ldd "$BINARY" | sed 's/^/  /'
} > "$DIST/$ARCHIVE_NAME.build-info.txt"

rm -rf "$DIST/linux-staging"
echo "==> Done"
echo "$ARCHIVE"
echo "$ARCHIVE.sha256"
