#!/bin/bash
set -euo pipefail
app="$1"
echo "app bundle: $(du -sk "$app" | cut -f1) KB"
[ -f "$app/Vouy" ] && echo "main binary: $(( $(stat -f %z "$app/Vouy") / 1024 )) KB"
if [ -d "$app/PlugIns/VouyWidgets.appex" ]; then
  echo "widgets: $(du -sk "$app/PlugIns/VouyWidgets.appex" | cut -f1) KB"
fi
echo "pictures: $(find "$app" -maxdepth 1 -name '*.webp' -exec stat -f %z {} + | awk '{s+=$1} END {print int(s/1024)}') KB"
if [ -f "$app/Assets.car" ]; then echo "assets: $(( $(stat -f %z "$app/Assets.car") / 1024 )) KB"; fi

slim="$(mktemp -d)"
cp -R "$app" "$slim/Vouy.app"
rm -rf "$slim/Vouy.app/PlugIns/"*.xctest "$slim/Vouy.app/Frameworks/"XC* "$slim/Vouy.app/Frameworks/"libXC*
find "$slim/Vouy.app" -type f \( -name Vouy -o -name VouyWidgets -o -name VouyNotify \) -exec strip -rSTx {} \; 2>/dev/null || true
echo "main binary without symbols: $(( $(stat -f %z "$slim/Vouy.app/Vouy") / 1024 )) KB"
echo "installed without symbols: $(du -sk "$slim/Vouy.app" | cut -f1) KB"
(cd "$slim" && zip -qr9 app.zip Vouy.app)
echo "zipped, close to the download: $(( $(stat -f %z "$slim/app.zip") / 1024 )) KB"
rm -rf "$slim"
