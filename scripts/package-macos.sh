#!/usr/bin/env bash
# Build a drag-and-drop macOS DMG containing an ad-hoc signed QCDesigner.app
# and an Applications link. Output goes to dist/ at the repository root.
#
# Requires cargo-bundle at the pinned version below:
#   cargo install cargo-bundle --version 0.10.0 --locked
set -euo pipefail

CARGO_BUNDLE_VERSION="0.10.0"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "error: this script must run on macOS" >&2
  exit 1
fi

for tool in cargo rustc codesign hdiutil shasum; do
  command -v "$tool" >/dev/null || { echo "error: $tool not found" >&2; exit 1; }
done

installed_bundle="$(cargo bundle --version 2>/dev/null | awk '{print $2}' | sed 's/^v//' || true)"
if [[ "$installed_bundle" != "$CARGO_BUNDLE_VERSION" ]]; then
  echo "error: cargo-bundle $CARGO_BUNDLE_VERSION is required (found: ${installed_bundle:-none})" >&2
  echo "install it with: cargo install cargo-bundle --version $CARGO_BUNDLE_VERSION --locked" >&2
  exit 1
fi

APP_NAME="QCDesigner"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
ARCH="$(uname -m)"
case "$ARCH" in
  arm64) ARCH_LABEL="arm64" ;;
  x86_64) ARCH_LABEL="x86_64" ;;
  *) echo "error: unsupported architecture $ARCH" >&2; exit 1 ;;
esac

DIST="$REPO_ROOT/dist"
STAGE_ROOT="$DIST/macos-staging"
STAGE="$STAGE_ROOT/$APP_NAME"
DMG_NAME="$APP_NAME-$VERSION-macos-$ARCH_LABEL.dmg"
DMG="$DIST/$DMG_NAME"

echo "==> Building release binary (locked)"
cargo build --release --locked < /dev/null

echo "==> Bundling $APP_NAME.app with cargo-bundle $CARGO_BUNDLE_VERSION"
cargo bundle --release --format osx < /dev/null
BUNDLE_APP="$REPO_ROOT/target/release/bundle/osx/$APP_NAME.app"
if [[ ! -d "$BUNDLE_APP" ]]; then
  echo "error: expected bundle not found at $BUNDLE_APP" >&2
  exit 1
fi

echo "==> Staging the DMG contents"
rm -rf "$STAGE_ROOT"
mkdir -p "$STAGE"
cp -R "$BUNDLE_APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
cp "$REPO_ROOT/LICENSE" "$REPO_ROOT/THIRD_PARTY_FONTS.md" "$STAGE/"

echo "==> Ad-hoc signing the finished bundle"
codesign --force --sign - "$STAGE/$APP_NAME.app"
codesign --verify --deep --strict "$STAGE/$APP_NAME.app"

cat > "$STAGE/README-FIRST-RUN.txt" <<EOF
QCDesigner $VERSION (macOS $ARCH_LABEL) - first run

1. Drag QCDesigner.app onto the Applications folder, then eject this disk image.
2. This build is ad-hoc signed, not signed with a Developer ID and not notarised.
   macOS may refuse to open it the first time ("cannot be opened because the
   developer cannot be verified").
3. To allow it, open System Settings > Privacy & Security, scroll to the message
   about QCDesigner and choose "Open Anyway", then confirm. Some macOS versions
   instead let you Control-click the app in Applications and choose Open.
   See https://support.apple.com/en-us/102445.
4. Only run builds you trust. The build is not a verified release; see the
   project README for its test status.

Licence: LICENSE (MIT). Bundled font licences: THIRD_PARTY_FONTS.md.
EOF

echo "==> Creating $DMG_NAME"
# hdiutil create -srcfolder fails with "Resource busy" on some hosts, so copy the
# staged files into a writable image we mount ourselves, then convert it.
mkdir -p "$DIST"
rm -f "$DMG"
# The writable image and its mount point live in a temporary directory because
# attaching images under a removable or external repository volume can fail.
WORK="$(mktemp -d "${TMPDIR:-/tmp}/qcdesigner-dmg.XXXXXX")"
RW_IMAGE="$WORK/rw.dmg"
MOUNT_POINT="$WORK/mnt"
trap 'hdiutil detach "$MOUNT_POINT" -quiet 2>/dev/null || true; rm -rf "$WORK"' EXIT
SIZE_MB="$(( $(du -sm "$STAGE" | awk '{print $1}') + 64 ))"
rm -f "$RW_IMAGE"
hdiutil create -size "${SIZE_MB}m" -fs HFS+ -volname "$APP_NAME" -ov "$RW_IMAGE" >/dev/null
mkdir -p "$MOUNT_POINT"
hdiutil attach -nobrowse -noverify -noautoopen -mountpoint "$MOUNT_POINT" "$RW_IMAGE" >/dev/null
ditto "$STAGE" "$MOUNT_POINT"
hdiutil detach "$MOUNT_POINT" -quiet
hdiutil convert "$RW_IMAGE" -format UDZO -o "$DMG" >/dev/null
trap - EXIT
rm -rf "$WORK"

echo "==> Writing checksum and build metadata"
(cd "$DIST" && shasum -a 256 "$DMG_NAME" > "$DMG_NAME.sha256")
cat > "$DIST/$DMG_NAME.build-info.txt" <<EOF
package: $APP_NAME $VERSION
artifact: $DMG_NAME
commit: $(git rev-parse HEAD 2>/dev/null || echo unknown)$(git diff --quiet HEAD -- 2>/dev/null || echo " (uncommitted changes)")
rust: $(rustc --version)
cargo: $(cargo --version)
cargo-bundle: $CARGO_BUNDLE_VERSION
target: $(rustc -vV | sed -n 's/^host: //p')
runner: $(sw_vers -productName) $(sw_vers -productVersion) ($ARCH)
built: $(date -u +%Y-%m-%dT%H:%M:%SZ)
EOF

rm -rf "$STAGE_ROOT"
echo "==> Done"
echo "$DMG"
echo "$DMG.sha256"
