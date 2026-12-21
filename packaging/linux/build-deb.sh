#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "$SCRIPT_DIR/../.." && pwd)"

BIN_DIR="$REPO_ROOT/target/release"
OUT_DIR="$SCRIPT_DIR/dist"
VERSION="0.1.0"
ARCH="amd64"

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

DESKTOP_FILE="$SCRIPT_DIR/org.worldtree.knowledgemap.desktop"
CONTROL_IN="$SCRIPT_DIR/DEBIAN/control.in"
ICON_256="$REPO_ROOT/src-tauri/icons/icon.png"
ICON_128="$REPO_ROOT/src-tauri/icons/128x128.png"
ICON_32="$REPO_ROOT/src-tauri/icons/32x32.png"
SEED_CORPUS_DIR="$REPO_ROOT/seed-corpus"

for required in "$DESKTOP_FILE" "$CONTROL_IN" "$ICON_256" "$ICON_128" "$ICON_32"; do
    if [[ ! -f "$required" ]]; then
        echo "Error: missing required packaging asset: $required" >&2
        exit 1
    fi
done
if [[ ! -d "$SEED_CORPUS_DIR" ]]; then
    echo "Error: missing seed-corpus directory: $SEED_CORPUS_DIR" >&2
    exit 1
fi

if command -v desktop-file-validate >/dev/null 2>&1; then
    desktop-file-validate "$DESKTOP_FILE"
fi

STAGE_BASE="$SCRIPT_DIR/stage"
mkdir -p "$STAGE_BASE"
STAGE_ROOT="$(mktemp -d "$STAGE_BASE/deb-${VERSION}-${ARCH}.XXXXXX")"
trap 'rm -rf "$STAGE_ROOT"' EXIT
PKG_ROOT="$STAGE_ROOT/pkg"
mkdir -p \
    "$PKG_ROOT/DEBIAN" \
    "$PKG_ROOT/usr/bin" \
    "$PKG_ROOT/usr/share/applications" \
    "$PKG_ROOT/usr/share/icons/hicolor/256x256/apps" \
    "$PKG_ROOT/usr/share/icons/hicolor/128x128/apps" \
    "$PKG_ROOT/usr/share/icons/hicolor/32x32/apps" \
    "$PKG_ROOT/usr/share/worldtree/seed-corpus" \
    "$PKG_ROOT/usr/share/doc/worldtree-desktop" \
    "$OUT_DIR"

cp "$DESKTOP_BIN" "$PKG_ROOT/usr/bin/worldtree-desktop"
cp "$CLI_BIN" "$PKG_ROOT/usr/bin/worldtree-cli"
chmod 0755 "$PKG_ROOT/usr/bin/worldtree-desktop" "$PKG_ROOT/usr/bin/worldtree-cli"

if command -v strip >/dev/null 2>&1; then
    strip --strip-unneeded "$PKG_ROOT/usr/bin/worldtree-desktop" "$PKG_ROOT/usr/bin/worldtree-cli"
fi

cp "$DESKTOP_FILE" "$PKG_ROOT/usr/share/applications/org.worldtree.knowledgemap.desktop"
chmod 0644 "$PKG_ROOT/usr/share/applications/org.worldtree.knowledgemap.desktop"

cp "$ICON_256" "$PKG_ROOT/usr/share/icons/hicolor/256x256/apps/worldtree-desktop.png"
cp "$ICON_128" "$PKG_ROOT/usr/share/icons/hicolor/128x128/apps/worldtree-desktop.png"
cp "$ICON_32" "$PKG_ROOT/usr/share/icons/hicolor/32x32/apps/worldtree-desktop.png"
chmod 0644 \
    "$PKG_ROOT/usr/share/icons/hicolor/256x256/apps/worldtree-desktop.png" \
    "$PKG_ROOT/usr/share/icons/hicolor/128x128/apps/worldtree-desktop.png" \
    "$PKG_ROOT/usr/share/icons/hicolor/32x32/apps/worldtree-desktop.png"

cp -a "$SEED_CORPUS_DIR/." "$PKG_ROOT/usr/share/worldtree/seed-corpus/"
find "$PKG_ROOT/usr/share/worldtree/seed-corpus" -type d -exec chmod 0755 {} +
find "$PKG_ROOT/usr/share/worldtree/seed-corpus" -type f -exec chmod 0644 {} +

if [[ -f "$REPO_ROOT/README.md" ]]; then
    cp "$REPO_ROOT/README.md" "$PKG_ROOT/usr/share/doc/worldtree-desktop/README.md"
    chmod 0644 "$PKG_ROOT/usr/share/doc/worldtree-desktop/README.md"
fi

cat > "$PKG_ROOT/usr/share/doc/worldtree-desktop/copyright" <<'EOF'
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: WorldTree
Source: https://github.com/simple-calcate/WorldTree

Files: *
Copyright: WorldTree Contributors
License: MIT or Apache-2.0
EOF
chmod 0644 "$PKG_ROOT/usr/share/doc/worldtree-desktop/copyright"

INSTALLED_SIZE="$(du -sk "$PKG_ROOT/usr" | awk '{print $1}')"
sed \
    -e "s/@VERSION@/${VERSION}/g" \
    -e "s/@ARCH@/${ARCH}/g" \
    -e "s/@INSTALLED_SIZE@/${INSTALLED_SIZE}/g" \
    "$CONTROL_IN" > "$PKG_ROOT/DEBIAN/control"
chmod 0644 "$PKG_ROOT/DEBIAN/control"
chmod 0755 "$PKG_ROOT/DEBIAN"
find "$PKG_ROOT" -type d -exec chmod 0755 {} +

DEB_PATH="$OUT_DIR/worldtree-desktop_${VERSION}_${ARCH}.deb"
rm -f "$DEB_PATH"

if command -v dpkg-deb >/dev/null 2>&1; then
    dpkg-deb --root-owner-group --build "$PKG_ROOT" "$DEB_PATH"
    echo "Built .deb with dpkg-deb: $DEB_PATH"
else
    AR_DIR="$STAGE_ROOT/ar"
    mkdir -p "$AR_DIR"
    printf '2.0\n' > "$AR_DIR/debian-binary"
    tar --numeric-owner --owner=0 --group=0 -C "$PKG_ROOT/DEBIAN" -czf "$AR_DIR/control.tar.gz" .
    tar --numeric-owner --owner=0 --group=0 --exclude='./DEBIAN' -C "$PKG_ROOT" -czf "$AR_DIR/data.tar.gz" .
    ar rcs "$DEB_PATH" "$AR_DIR/debian-binary" "$AR_DIR/control.tar.gz" "$AR_DIR/data.tar.gz"
    echo "Built .deb with ar/tar fallback (dpkg-deb unavailable): $DEB_PATH"
fi

ls -lh "$DEB_PATH"
