#!/usr/bin/env bash
set -euo pipefail

# Packages Kiln + bundled llama-server runtime for Linux x86_64 into a .tar.gz archive.
# Usage:
#   scripts/package-linux.sh <version> <variant> <kiln_binary> <runtime_dir> [output_dir]
# Example:
#   scripts/package-linux.sh v0.1.0 vulkan target/release/kiln /tmp/llama-runtime dist
#   scripts/package-linux.sh v0.1.0 cuda target/release/kiln ./runtime dist

VERSION="${1:?version required (e.g. v0.1.0)}"
VARIANT="${2:?variant required (e.g. vulkan or cuda)}"
KILN_BIN="${3:?path to release kiln binary required}"
RUNTIME_DIR="${4:?path to llama-server runtime directory required}"
OUT_DIR="${5:-dist}"

ARCHIVE_ROOT_NAME="kiln-${VERSION}-linux-x86_64-${VARIANT}"
STAGE_DIR="$(mktemp -d "${TMPDIR:-/tmp}/kiln-linux-stage.XXXXXX")"
trap 'rm -rf "$STAGE_DIR"' EXIT

PKG_DIR="$STAGE_DIR/$ARCHIVE_ROOT_NAME"
mkdir -p "$PKG_DIR/runtime" "$PKG_DIR/share/applications" "$PKG_DIR/share/icons" "$OUT_DIR"

echo "==> Copying kiln binary..."
cp "$KILN_BIN" "$PKG_DIR/kiln"
chmod +x "$PKG_DIR/kiln"

echo "==> Bundling llama-server runtime from ${RUNTIME_DIR}..."
if [ ! -f "$RUNTIME_DIR/llama-server" ]; then
  echo "ERROR: llama-server not found in ${RUNTIME_DIR}" >&2
  exit 1
fi
cp -a "$RUNTIME_DIR/llama-server" "$PKG_DIR/runtime/"
chmod +x "$PKG_DIR/runtime/llama-server"

shopt -s nullglob
for lib in \
  "$RUNTIME_DIR"/libggml*.so* \
  "$RUNTIME_DIR"/libllama.so* \
  "$RUNTIME_DIR"/libllama-common*.so* \
  "$RUNTIME_DIR"/libllama-server-impl*.so* \
  "$RUNTIME_DIR"/libmtmd*.so*; do
  cp -a "$lib" "$PKG_DIR/runtime/"
done
if [ -f "$RUNTIME_DIR/LICENSE" ]; then
  cp "$RUNTIME_DIR/LICENSE" "$PKG_DIR/runtime/LICENSE-llama.cpp"
fi
shopt -u nullglob

echo "==> Copying desktop entry, icon, and README..."
cp packaging/linux/kiln.desktop "$PKG_DIR/share/applications/kiln.desktop"
cp assets/kiln-icon-256.png "$PKG_DIR/share/icons/kiln.png"
if [ -f README.md ]; then
  cp README.md "$PKG_DIR/README.md"
fi

echo "==> Verifying bundled llama-server runs..."
LD_LIBRARY_PATH="$PKG_DIR/runtime" "$PKG_DIR/runtime/llama-server" --version

ARCHIVE_PATH="$OUT_DIR/${ARCHIVE_ROOT_NAME}.tar.gz"
tar -C "$STAGE_DIR" -czf "$ARCHIVE_PATH" "$ARCHIVE_ROOT_NAME"

echo "==> Created $ARCHIVE_PATH ($(du -h "$ARCHIVE_PATH" | cut -f1))"
