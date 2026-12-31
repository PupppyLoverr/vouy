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
