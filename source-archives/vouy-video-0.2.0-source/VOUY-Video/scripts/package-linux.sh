#!/usr/bin/env bash
# Builds the release program and puts a tar.xz, a .deb and an AppImage into dist/.
set -euo pipefail
cd "$(dirname "$0")/.."
ARCH="$(uname -m)"
VERSION="$(sed -n '/\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
TARGET="${CARGO_TARGET_DIR:-target}"
[ -d "third_party/ffmpeg/linux-$ARCH/lib" ] || scripts/build-ffmpeg.sh "linux-$ARCH"
# Rust makes many copies of the same machine code. The linker that comes with it (LLD) can keep one of each.
${CARGO:-cargo} rustc --profile compact --locked -p vv-desktop --bin vouy-video -- -C link-arg=-Wl,--icf=all

ROOT="$(mktemp -d)"
trap 'rm -rf "$ROOT"' EXIT
APP="$ROOT/vouy-video-$VERSION-linux-$ARCH"
mkdir -p "$APP/licenses" dist
cp "$TARGET/compact/vouy-video" "$APP/"
strip "$APP/vouy-video"
cp packaging/linux/vouy-video.desktop packaging/linux/vouy-video.xml packaging/linux/install.sh "$APP/"
cp packaging/icon-256.png "$APP/vouy-video.png"
cp docs/manual.md "$APP/MANUAL.md" 2>/dev/null || true
scripts/licenses.sh "$APP/licenses"
tar -C "$ROOT" -c "$(basename "$APP")" | xz -9e > "dist/vouy-video-$VERSION-linux-$ARCH.tar.xz"

place() { # folder
  install -Dm755 "$APP/vouy-video" "$1/usr/bin/vouy-video"
  install -Dm644 "$APP/vouy-video.desktop" "$1/usr/share/applications/vouy-video.desktop"
  install -Dm644 "$APP/vouy-video.xml" "$1/usr/share/mime/packages/vouy-video.xml"
  install -Dm644 "$APP/vouy-video.png" "$1/usr/share/icons/hicolor/256x256/apps/vouy-video.png"
  mkdir -p "$1/usr/share/doc/vouy-video" && cp -r "$APP/licenses" "$1/usr/share/doc/vouy-video/"
}

DEB="$ROOT/deb"
place "$DEB"
mkdir -p "$DEB/DEBIAN"
cat > "$DEB/DEBIAN/control" <<CONTROL
Package: vouy-video
Version: $VERSION
Architecture: $(dpkg --print-architecture 2>/dev/null || echo amd64)
Maintainer: Vouy <noreply@vouy.app>
Section: video
Priority: optional
Installed-Size: $(du -sk "$DEB/usr" | cut -f1)
Depends: libc6, libasound2t64 | libasound2, libfontconfig1, libxkbcommon0, libxkbcommon-x11-0, libxcb1, libwayland-client0, libvulkan1
Description: Video editor for people and AI agents
 A multitrack video editor with motion graphics, colour, sound and an MCP server.
CONTROL
dpkg-deb --root-owner-group -Zxz --build "$DEB" "dist/vouy-video_${VERSION}_$(dpkg --print-architecture 2>/dev/null || echo amd64).deb" >/dev/null

TOOL="${APPIMAGETOOL:-third_party/appimagetool-$ARCH.AppImage}"
if [ ! -x "$TOOL" ]; then
  curl -fsSL --retry 3 -o "$TOOL" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$ARCH.AppImage" && chmod +x "$TOOL"
fi
chmod 755 "$ROOT"
DIR="$ROOT/AppDir"
place "$DIR"
cp "$APP/vouy-video.desktop" "$APP/vouy-video.png" "$DIR/"
cat > "$DIR/AppRun" <<'RUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/vouy-video" "$@"
RUN
chmod +x "$DIR/AppRun"
ONE="dist/V-O-U-Y-VIDEO-$VERSION-$ARCH.AppImage"
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$ARCH" "$TOOL" --mksquashfs-opt -Xcompression-level --mksquashfs-opt 22 --mksquashfs-opt -b --mksquashfs-opt 1M "$DIR" "$ONE" >/dev/null 2>&1

ls -l dist | awk 'NR>1 {printf "%-52s %6.1f MB\n", $9, $5/1048576}'
# The AppImage is the whole app in one file. It runs as it is and stays packed on the disk.
echo "On the disk: $(du -m --apparent-size "$ONE" | cut -f1) MB as AppImage, $(du -sm --apparent-size "$APP" | cut -f1) MB unpacked (.deb and .tar.xz)"
[ "$(stat -c %s "$ONE")" -le 52428800 ] || { echo "The app is larger than 50 MB."; exit 1; }
