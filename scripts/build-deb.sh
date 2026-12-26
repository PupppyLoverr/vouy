#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
arch="${1:-}"
case "$arch" in
    amd64) zig_arch=x86_64 ;;
    arm64) zig_arch=aarch64 ;;
    *) printf 'usage: %s <amd64|arm64>\n' "$0" >&2; exit 2 ;;
esac

export PATH="$HOME/.local/zig-0.17.1:$PATH"
command -v zig >/dev/null || { printf 'build-deb: Zig 0.17.1 is required\n' >&2; exit 1; }
version="$(awk '/^\[package\]/{p=1;next}/^\[/{p=0}p&&/^version[[:space:]]*=/{gsub(/[[:space:]"]/, "", $3); print $3; exit}' "$repo_root/app/Cargo.toml")"
[[ -n "$version" ]] || { printf 'build-deb: could not read the app version\n' >&2; exit 1; }

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
zig build -Doptimize=ReleaseFast -Dtarget="${zig_arch}-linux-gnu.2.41" --prefix "$stage/install" --build-file "$repo_root/build.zig"

root="$stage/root"
control="$stage/control"
mkdir -p "$root/usr/bin" "$root/usr/share/doc/vouy" "$control"
install -m 0755 "$stage/install/bin/vouy" "$root/usr/bin/vouy"
install -m 0644 "$repo_root/LICENSE" "$root/usr/share/doc/vouy/copyright"
printf 'Package: vouy\nVersion: %s\nArchitecture: %s\nMaintainer: Vouy <hello@vo.uy>\nDepends: libc6 (>= 2.41)\nRecommends: libsecret-tools\nDescription: Vouy local-first assistant engine\n Standalone command-line engine for Vouy.\n' "$version" "$arch" > "$control/control"

output="$repo_root/dist/deb/vouy_${version}_${arch}.deb"
python3 "$repo_root/scripts/make-deb.py" "$control" "$root" "$output"
printf '%s\n' "$output"
