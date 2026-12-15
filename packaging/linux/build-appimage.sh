#!/bin/bash
# Gera dist/PineShot-<versão>-x86_64.AppImage.
# Uso: packaging/linux/build-appimage.sh [--skip-build]
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/pineshot-target}"
VERSION="$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$REPO/Cargo.toml" | head -1)"

if [ "${1:-}" != "--skip-build" ]; then
  bash "$HERE/build-linux.sh"
fi
BIN="$CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release/PineShot"
[ -x "$BIN" ] || { echo "binário não encontrado: $BIN" >&2; exit 1; }

# appimagetool (baixado uma vez para ~/.local/bin)
TOOL="$HOME/.local/bin/appimagetool"
if [ ! -x "$TOOL" ]; then
  mkdir -p "$HOME/.local/bin"
  curl -sSfL -o "$TOOL" \
    "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
  chmod +x "$TOOL"
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
APPDIR="$WORK/PineShot.AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/icons/hicolor/256x256/apps"
install -m755 "$BIN" "$APPDIR/usr/bin/PineShot"
install -m755 "$HERE/AppRun" "$APPDIR/AppRun"
sed -i 's/\r$//' "$APPDIR/AppRun"
install -m644 "$HERE/pineshot.desktop" "$APPDIR/pineshot.desktop"
sed -i 's/\r$//' "$APPDIR/pineshot.desktop"
cp "$APPDIR/pineshot.desktop" "$APPDIR/usr/share/applications/"
install -m644 "$REPO/assets/pineshot.png" "$APPDIR/pineshot.png"
cp "$APPDIR/pineshot.png" "$APPDIR/usr/share/icons/hicolor/256x256/apps/"
ln -s pineshot.png "$APPDIR/.DirIcon"

mkdir -p "$REPO/dist"
OUT="$REPO/dist/PineShot-$VERSION-x86_64.AppImage"
# Sem FUSE no ambiente de build: o appimagetool roda extraído.
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" --no-appstream "$APPDIR" "$OUT"
ls -la "$OUT"
