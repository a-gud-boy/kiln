#!/usr/bin/env bash
set -euo pipefail

# Packages Kiln.app (with optional bundled llama-server runtime) into an ad-hoc signed .dmg.
# Usage:
#   scripts/package-macos.sh <version> <kiln_binary> <runtime_dir> [output_dir]

VERSION="${1:?version required (e.g. v0.1.0)}"
KILN_BIN="${2:?path to release kiln binary required}"
RUNTIME_DIR="${3:?path to llama-server runtime directory required}"
OUT_DIR="${4:-dist}"

CLEAN_VERSION="${VERSION#v}"
APP_NAME="Kiln"
STAGE_DIR="$(mktemp -d "${TMPDIR:-/tmp}/kiln-macos-stage.XXXXXX")"
trap 'rm -rf "$STAGE_DIR"' EXIT

APP_DIR="$STAGE_DIR/${APP_NAME}.app"
CONTENTS_DIR="$APP_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"
BUNDLE_RUNTIME_DIR="$RESOURCES_DIR/runtime"

mkdir -p "$MACOS_DIR" "$BUNDLE_RUNTIME_DIR" "$OUT_DIR"

echo "==> Copying kiln binary..."
cp "$KILN_BIN" "$MACOS_DIR/kiln"
chmod +x "$MACOS_DIR/kiln"

echo "==> Installing Info.plist (version ${CLEAN_VERSION})..."
sed "s/@VERSION@/${CLEAN_VERSION}/g" packaging/macos/Info.plist > "$CONTENTS_DIR/Info.plist"

echo "==> Generating Kiln.icns from assets/kiln-icon-256.png..."
ICONSET_DIR="$STAGE_DIR/Kiln.iconset"
mkdir -p "$ICONSET_DIR"
SRC_PNG="assets/kiln-icon-256.png"
sips -z 16 16     "$SRC_PNG" --out "$ICONSET_DIR/icon_16x16.png" >/dev/null
sips -z 32 32     "$SRC_PNG" --out "$ICONSET_DIR/icon_16x16@2x.png" >/dev/null
sips -z 32 32     "$SRC_PNG" --out "$ICONSET_DIR/icon_32x32.png" >/dev/null
sips -z 64 64     "$SRC_PNG" --out "$ICONSET_DIR/icon_32x32@2x.png" >/dev/null
sips -z 128 128   "$SRC_PNG" --out "$ICONSET_DIR/icon_128x128.png" >/dev/null
sips -z 256 256   "$SRC_PNG" --out "$ICONSET_DIR/icon_128x128@2x.png" >/dev/null
sips -z 256 256   "$SRC_PNG" --out "$ICONSET_DIR/icon_256x256.png" >/dev/null
sips -z 512 512   "$SRC_PNG" --out "$ICONSET_DIR/icon_256x256@2x.png" >/dev/null
sips -z 512 512   "$SRC_PNG" --out "$ICONSET_DIR/icon_512x512.png" >/dev/null
iconutil -c icns "$ICONSET_DIR" -o "$RESOURCES_DIR/Kiln.icns"

echo "==> Bundling llama-server runtime from ${RUNTIME_DIR}..."
if [ ! -f "$RUNTIME_DIR/llama-server" ]; then
  echo "ERROR: llama-server not found in ${RUNTIME_DIR}" >&2
  exit 1
fi
cp -a "$RUNTIME_DIR/llama-server" "$BUNDLE_RUNTIME_DIR/"
chmod +x "$BUNDLE_RUNTIME_DIR/llama-server"

# Copy shared libraries needed by llama-server (preserving symlinks)
shopt -s nullglob
for lib in \
  "$RUNTIME_DIR"/libggml*.dylib \
  "$RUNTIME_DIR"/libllama.dylib \
  "$RUNTIME_DIR"/libllama.[0-9]*.dylib \
  "$RUNTIME_DIR"/libllama-common*.dylib \
  "$RUNTIME_DIR"/libllama-server-impl*.dylib \
  "$RUNTIME_DIR"/libmtmd*.dylib; do
  cp -a "$lib" "$BUNDLE_RUNTIME_DIR/"
done
if [ -f "$RUNTIME_DIR/LICENSE" ]; then
  cp "$RUNTIME_DIR/LICENSE" "$BUNDLE_RUNTIME_DIR/LICENSE-llama.cpp"
fi
shopt -u nullglob

echo "==> Ad-hoc signing bundled libraries, llama-server, and Kiln.app..."
find "$BUNDLE_RUNTIME_DIR" -type f -name '*.dylib' -exec codesign --force --sign - {} \;
codesign --force --sign - "$BUNDLE_RUNTIME_DIR/llama-server"
codesign --force --deep --sign - "$APP_DIR"
codesign --verify --deep --strict "$APP_DIR"

echo "==> Verifying signed bundled llama-server runs..."
DYLD_LIBRARY_PATH="$BUNDLE_RUNTIME_DIR" "$BUNDLE_RUNTIME_DIR/llama-server" --version

echo "==> Creating DMG installer..."
DMG_ROOT="$STAGE_DIR/dmg-root"
mkdir -p "$DMG_ROOT"
cp -a "$APP_DIR" "$DMG_ROOT/"
ln -s /Applications "$DMG_ROOT/Applications"

DMG_PATH="$OUT_DIR/kiln-${VERSION}-macos-arm64.dmg"
rm -f "$DMG_PATH"

for attempt in 1 2 3; do
  if hdiutil create \
    -volname "$APP_NAME" \
    -srcfolder "$DMG_ROOT" \
    -ov \
    -format UDZO \
    "$DMG_PATH"; then
    break
  fi
  if [ "$attempt" -eq 3 ]; then
    echo "ERROR: hdiutil create failed after 3 attempts" >&2
    exit 1
  fi
  echo "hdiutil busy (attempt $attempt), retrying in 3s..."
  sleep 3
done

echo "==> Created $DMG_PATH ($(du -h "$DMG_PATH" | cut -f1))"
