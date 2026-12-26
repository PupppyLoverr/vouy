#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
arch="${1:-}"
case "$arch" in
    amd64|arm64) ;;
    *) printf 'usage: %s <amd64|arm64>\n' "$0" >&2; exit 2 ;;
esac

version="$(awk '/^\[package\]/{p=1;next}/^\[/{p=0}p&&/^version[[:space:]]*=/{gsub(/[[:space:]"]/, "", $3); print $3; exit}' "$repo_root/app/Cargo.toml")"
app_bin="$repo_root/app/target/release/vouy-app"
[[ -x "$app_bin" ]] || { printf 'build-desktop-deb: build app/target/release/vouy-app first\n' >&2; exit 1; }

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
root="$stage/root"
control="$stage/control"
mkdir -p "$root/usr/lib/vouy" "$root/usr/bin" "$root/usr/share/applications" "$root/usr/share/icons/hicolor/512x512/apps" "$control"
install -m 0755 "$app_bin" "$root/usr/lib/vouy/vouy-app"
printf '#!/bin/sh\nexec /usr/lib/vouy/vouy-app --gui "$@"\n' > "$root/usr/bin/vouy-desktop"
chmod 0755 "$root/usr/bin/vouy-desktop"
printf '[Desktop Entry]\nType=Application\nName=Vouy\nExec=/usr/bin/vouy-desktop\nIcon=vouy\nCategories=Development;\nTerminal=false\nStartupWMClass=uy.vo.app\n' > "$root/usr/share/applications/uy.vo.app.desktop"
install -m 0644 "$repo_root/app/assets/icon/vouy-full.png" "$root/usr/share/icons/hicolor/512x512/apps/vouy.png"
printf 'Package: vouy-desktop\nVersion: %s\nArchitecture: %s\nMaintainer: Vouy <hello@vo.uy>\nDepends: vouy (= %s)\nDescription: Vouy desktop application\n Desktop interface for the Vouy assistant.\n' "$version" "$arch" "$version" > "$control/control"

output="$repo_root/dist/deb/vouy-desktop_${version}_${arch}.deb"
python3 "$repo_root/scripts/make-deb.py" "$control" "$root" "$output"
printf '%s\n' "$output"
