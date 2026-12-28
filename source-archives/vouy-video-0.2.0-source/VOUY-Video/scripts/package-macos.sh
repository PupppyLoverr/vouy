#!/usr/bin/env bash
# Builds "V-O-U-Y VIDEO.app" and a .dmg for the Mac this runs on. The app is signed for this machine only (ad hoc).
set -euo pipefail
cd "$(dirname "$0")/.."
ARCH="$(uname -m)"
VERSION="$(sed -n '/\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-12.0}"
[ -d "third_party/ffmpeg/macos-$ARCH/lib" ] || scripts/build-ffmpeg.sh "macos-$ARCH"
cargo build --profile compact --locked -p vv-desktop

ROOT="$(mktemp -d)"
trap 'rm -rf "$ROOT"' EXIT
APP="$ROOT/V-O-U-Y VIDEO.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/licenses" dist
cp target/compact/vouy-video "$APP/Contents/MacOS/"
strip "$APP/Contents/MacOS/"*
scripts/licenses.sh "$APP/Contents/Resources/licenses"

SET="$ROOT/icon.iconset"
mkdir "$SET"
for s in 16 32 128 256 512; do
  sips -z $s $s packaging/icon-512.png --out "$SET/icon_${s}x${s}.png" >/dev/null
  [ $s = 512 ] || sips -z $((s * 2)) $((s * 2)) packaging/icon-512.png --out "$SET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$SET" -o "$APP/Contents/Resources/icon.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>V-O-U-Y VIDEO</string>
  <key>CFBundleDisplayName</key><string>V-O-U-Y VIDEO</string>
  <key>CFBundleIdentifier</key><string>uy.vo.video</string>
  <key>CFBundleExecutable</key><string>vouy-video</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.video</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>To record a voice-over.</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>V-O-U-Y VIDEO project</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Owner</string>
      <key>CFBundleTypeExtensions</key><array><string>vvproj</string></array>
    </dict>
  </array>
</dict>
</plist>
PLIST
codesign --force --deep --sign - "$APP"
ln -s /Applications "$ROOT/Applications"
rm -rf "$SET"
hdiutil create -quiet -volname "V-O-U-Y VIDEO" -srcfolder "$ROOT" -ov -format UDZO "dist/V-O-U-Y-VIDEO-$VERSION-macos-$ARCH.dmg"
DMG="dist/V-O-U-Y-VIDEO-$VERSION-macos-$ARCH.dmg"
echo "Image: $(du -m "$DMG" | cut -f1) MB, unpacked $(du -sm "$APP" | cut -f1) MB"
[ "$(du -m "$DMG" | cut -f1)" -lt 50 ] || { echo "The app is larger than 50 MB."; exit 1; }
