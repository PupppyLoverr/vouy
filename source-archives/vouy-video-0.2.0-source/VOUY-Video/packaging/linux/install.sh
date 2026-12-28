#!/bin/sh
# Installs V-O-U-Y VIDEO for this user. "./install.sh remove" takes it away again.
set -e
HERE="$(cd "$(dirname "$0")" && pwd)"
APPS="$HOME/.local/opt/vouy-video"
BIN="$HOME/.local/bin"
SHARE="${XDG_DATA_HOME:-$HOME/.local/share}"
if [ "$1" = remove ]; then
  rm -rf "$APPS"
  rm -f "$BIN/vouy-video" "$SHARE/applications/vouy-video.desktop" "$SHARE/mime/packages/vouy-video.xml" \
    "$SHARE/icons/hicolor/256x256/apps/vouy-video.png"
  echo "Removed. Your projects and settings are still there."
  exit 0
fi
mkdir -p "$APPS" "$BIN" "$SHARE/applications" "$SHARE/mime/packages" "$SHARE/icons/hicolor/256x256/apps"
cp "$HERE/vouy-video" "$APPS/"
cp -r "$HERE/licenses" "$APPS/"
ln -sf "$APPS/vouy-video" "$BIN/vouy-video"
sed "s#^Exec=vouy-video#Exec=$APPS/vouy-video#" "$HERE/vouy-video.desktop" > "$SHARE/applications/vouy-video.desktop"
cp "$HERE/vouy-video.xml" "$SHARE/mime/packages/"
cp "$HERE/vouy-video.png" "$SHARE/icons/hicolor/256x256/apps/"
update-mime-database "$SHARE/mime" 2>/dev/null || true
update-desktop-database "$SHARE/applications" 2>/dev/null || true
echo "Installed. Start it from the app menu or with: vouy-video"
case ":$PATH:" in *":$BIN:"*) ;; *) echo "Add $BIN to your PATH to use the command line." ;; esac
