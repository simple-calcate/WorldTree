#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "$SCRIPT_DIR/../.." && pwd)"

BIN_DIR="$REPO_ROOT/target/release"
OUT_DIR="$SCRIPT_DIR/dist"
VERSION="0.1.0"
ARCH="x86_64"

while [[ $# -gt 0 ]]; do
    case "$1" in
        --bin-dir)
            BIN_DIR="${2:?Missing value for --bin-dir}"
            shift 2
            ;;
        --out-dir)
            OUT_DIR="${2:?Missing value for --out-dir}"
            shift 2
            ;;
        --version)
            VERSION="${2:?Missing value for --version}"
            shift 2
            ;;
        --arch)
            ARCH="${2:?Missing value for --arch}"
            shift 2
            ;;
        -h|--help)
            echo "Usage: $0 [--bin-dir DIR] [--out-dir DIR] [--version VER] [--arch ARCH]"
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
done

DESKTOP_BIN="$BIN_DIR/worldtree-desktop"
CLI_BIN="$BIN_DIR/worldtree-cli"

if [[ ! -x "$DESKTOP_BIN" ]]; then
    echo "Error: missing or non-executable binary: $DESKTOP_BIN" >&2
    exit 1
fi
if [[ ! -x "$CLI_BIN" ]]; then
    echo "Error: missing or non-executable binary: $CLI_BIN" >&2
    exit 1
fi

APPRUN_SRC="$SCRIPT_DIR/AppRun"
DESKTOP_FILE="$SCRIPT_DIR/org.worldtree.knowledgemap.desktop"
ICON_256="$REPO_ROOT/src-tauri/icons/icon.png"
ICON_128="$REPO_ROOT/src-tauri/icons/128x128.png"
ICON_32="$REPO_ROOT/src-tauri/icons/32x32.png"
SEED_CORPUS_DIR="$REPO_ROOT/seed-corpus"

for required in "$APPRUN_SRC" "$DESKTOP_FILE" "$ICON_256" "$ICON_128" "$ICON_32"; do
    if [[ ! -f "$required" ]]; then
        echo "Error: missing required packaging asset: $required" >&2
        exit 1
    fi
done
if [[ ! -d "$SEED_CORPUS_DIR" ]]; then
    echo "Error: missing seed-corpus directory: $SEED_CORPUS_DIR" >&2
    exit 1
fi

if grep -q "GDK_BACKEND=x11" "$APPRUN_SRC"; then
    echo "Error: AppRun must NOT set GDK_BACKEND=x11" >&2
    exit 1
fi

if command -v desktop-file-validate >/dev/null 2>&1; then
    desktop-file-validate "$DESKTOP_FILE"
fi

mkdir -p "$OUT_DIR"
APPDIR="$OUT_DIR/WorldTree.AppDir"
rm -rf "$APPDIR"
mkdir -p \
    "$APPDIR/usr/bin" \
    "$APPDIR/usr/share/applications" \
    "$APPDIR/usr/share/icons/hicolor/256x256/apps" \
    "$APPDIR/usr/share/icons/hicolor/128x128/apps" \
    "$APPDIR/usr/share/icons/hicolor/32x32/apps" \
    "$APPDIR/usr/share/worldtree/seed-corpus"

cp "$APPRUN_SRC" "$APPDIR/AppRun"
chmod 0755 "$APPDIR/AppRun"

cp "$DESKTOP_BIN" "$APPDIR/usr/bin/worldtree-desktop"
cp "$CLI_BIN" "$APPDIR/usr/bin/worldtree-cli"
chmod 0755 "$APPDIR/usr/bin/worldtree-desktop" "$APPDIR/usr/bin/worldtree-cli"

if command -v strip >/dev/null 2>&1; then
    strip --strip-unneeded "$APPDIR/usr/bin/worldtree-desktop" "$APPDIR/usr/bin/worldtree-cli"
fi

cp "$DESKTOP_FILE" "$APPDIR/org.worldtree.knowledgemap.desktop"
cp "$DESKTOP_FILE" "$APPDIR/usr/share/applications/org.worldtree.knowledgemap.desktop"
chmod 0644 "$APPDIR/org.worldtree.knowledgemap.desktop" "$APPDIR/usr/share/applications/org.worldtree.knowledgemap.desktop"

cp "$ICON_256" "$APPDIR/worldtree-desktop.png"
cp "$ICON_256" "$APPDIR/.DirIcon"
cp "$ICON_256" "$APPDIR/usr/share/icons/hicolor/256x256/apps/worldtree-desktop.png"
cp "$ICON_128" "$APPDIR/usr/share/icons/hicolor/128x128/apps/worldtree-desktop.png"
cp "$ICON_32" "$APPDIR/usr/share/icons/hicolor/32x32/apps/worldtree-desktop.png"
chmod 0644 \
    "$APPDIR/worldtree-desktop.png" \
    "$APPDIR/.DirIcon" \
    "$APPDIR/usr/share/icons/hicolor/256x256/apps/worldtree-desktop.png" \
    "$APPDIR/usr/share/icons/hicolor/128x128/apps/worldtree-desktop.png" \
    "$APPDIR/usr/share/icons/hicolor/32x32/apps/worldtree-desktop.png"

cp -a "$SEED_CORPUS_DIR/." "$APPDIR/usr/share/worldtree/seed-corpus/"
find "$APPDIR/usr/share/worldtree/seed-corpus" -type d -exec chmod 0755 {} +
find "$APPDIR/usr/share/worldtree/seed-corpus" -type f -exec chmod 0644 {} +
find "$APPDIR" -type d -exec chmod 0755 {} +

APPIMAGE_PATH="$OUT_DIR/worldtree-desktop-${VERSION}-${ARCH}.AppImage"
ARCHIVE_PATH="$OUT_DIR/worldtree-desktop-${VERSION}-${ARCH}-appdir.tar.gz"

if command -v appimagetool >/dev/null 2>&1; then
    rm -f "$APPIMAGE_PATH"
    ARCH="$ARCH" appimagetool --no-appstream "$APPDIR" "$APPIMAGE_PATH"
    chmod 0755 "$APPIMAGE_PATH"
    echo "Built AppImage: $APPIMAGE_PATH"
    ls -lh "$APPIMAGE_PATH"
else
    rm -f "$ARCHIVE_PATH"
    tar --numeric-owner --owner=0 --group=0 -C "$OUT_DIR" -czf "$ARCHIVE_PATH" "WorldTree.AppDir"
    echo "Staged valid WorldTree.AppDir and archive (appimagetool not installed): $ARCHIVE_PATH"
    ls -lh "$ARCHIVE_PATH"
fi
