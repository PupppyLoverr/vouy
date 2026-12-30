#!/usr/bin/env bash
# Installs vo.uy Design for this user from the unpacked folder this script is in, or removes it again.
# Usage: ./install.sh | ./install.sh --uninstall
# Files go below ~/.local, or below $PREFIX when it is set.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
PREFIX="${PREFIX:-${HOME:?}/.local}"
case "$PREFIX" in /*) ;; *) PREFIX="$PWD/$PREFIX" ;; esac
ID="uy.vo.design"
DOC="share/doc/vouy-design"
FILES=(
  "bin/vouy-design"
  "share/applications/$ID.desktop"
  "share/mime/packages/$ID.xml"
  "share/metainfo/$ID.metainfo.xml"
  "share/icons/hicolor/512x512/apps/vouy-design.png"
  "share/icons/hicolor/scalable/apps/vouy-design.svg"
  "share/man/man1/vouy-design.1"
)

fail() { printf 'Error: %s\n' "$*" >&2; exit 1; }

refresh() {
  if command -v update-desktop-database >/dev/null; then update-desktop-database -q "$PREFIX/share/applications" 2>/dev/null || true; fi
  if command -v update-mime-database >/dev/null; then update-mime-database "$PREFIX/share/mime" >/dev/null 2>&1 || true; fi
  # An icon cache older than its folder is not used.
  if [ -d "$PREFIX/share/icons/hicolor" ]; then touch "$PREFIX/share/icons/hicolor"; fi
}

# Removes the caches that refresh made and the folders, unless other programs have files there.
clean() {
  cd "$PREFIX"
  if [ -z "$(find share/applications -name '*.desktop' 2>/dev/null)" ]; then rm -f share/applications/mimeinfo.cache; fi
  if [ -z "$(ls -A share/mime/packages 2>/dev/null)" ]; then
    for f in XMLnamespaces aliases generic-icons globs globs2 icons magic mime.cache subclasses treemagic types version; do
      rm -f "share/mime/$f"
    done
  fi
  rmdir share/mime/application 2>/dev/null || true
  for f in "${FILES[@]}" "$DOC"; do rmdir -p "$(dirname "$f")" 2>/dev/null || true; done
}

case "${1:-}" in
  --uninstall)
    if [ -d "$PREFIX" ]; then
      for f in "${FILES[@]}"; do rm -f "${PREFIX:?}/${f:?}"; done
      rm -rf "${PREFIX:?}/${DOC:?}"
      # vo.uy finds the program with this file. Another copy may have written it.
      NOTE="${VOUY_DESIGN_HOME:+$VOUY_DESIGN_HOME/data}"
      NOTE="${NOTE:-${XDG_DATA_HOME:-${HOME:-}/.local/share}/vouy-design}/install.json"
      if grep -qF "\"$PREFIX/bin/vouy-design\"" "$NOTE" 2>/dev/null; then rm -f "$NOTE"; fi
      refresh
      clean
    fi
    echo "Removed vo.uy Design from $PREFIX. Your designs and settings are still there."
    exit 0
    ;;
  "") ;;
  *) fail "Unknown argument $1. Use no argument to install, or --uninstall" ;;
esac

for f in "${FILES[@]}"; do [ -f "$HERE/$f" ] || fail "$HERE/$f is missing. Run this script from the unpacked download"; done
case "$PREFIX" in
  *[\"\\\$\`%]*|*$'\n'*) fail "The folder $PREFIX can not be used. Its path has one of \" \\ \$ \` % or a line break" ;;
esac
# A program that does not start here must not replace one that does.
"$HERE/bin/vouy-design" --version >/dev/null || fail "The program does not run on this system. The file REQUIREMENTS lists what it needs"

install -Dm755 "$HERE/bin/vouy-design" "$PREFIX/bin/vouy-design"
for f in "${FILES[@]:1}"; do install -Dm644 "$HERE/$f" "$PREFIX/$f"; done
while IFS= read -r line; do
  case "$line" in
    "Exec=vouy-design"*) printf 'Exec="%s/bin/vouy-design"%s\n' "$PREFIX" "${line#Exec=vouy-design}" ;;
    *) printf '%s\n' "$line" ;;
  esac
done < "$HERE/${FILES[1]}" > "$PREFIX/${FILES[1]}"
rm -rf "${PREFIX:?}/${DOC:?}"
mkdir -p "$PREFIX/$DOC"
for f in "$HERE/$DOC"/*; do install -m644 "$f" "$PREFIX/$DOC/"; done
refresh
echo "Installed vo.uy Design to $PREFIX/bin/vouy-design"
case ":${PATH:-}:" in
  *":$PREFIX/bin:"*) ;;
  *) echo "$PREFIX/bin is not in PATH. Start the app from the menu, or with the full path." ;;
esac
