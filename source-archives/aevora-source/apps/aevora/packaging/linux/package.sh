#!/usr/bin/env bash
# Builds the release and packs it as a .tar.gz and, where dpkg-deb exists, a .deb.
# Usage: packaging/linux/package.sh [--no-build]
set -euo pipefail

cd "$(dirname "$0")/../.."
app=aevora
id=uy.vo.aevora
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(uname -m)
out=target/package

[[ "${1:-}" == "--no-build" ]] || cargo build --release --locked -p desktop

root=$out/$app-$version-linux-$arch
mkdir -p "$out"
rm -rf "$root" "$out/deb"
install -Dm755 "target/release/$app" "$root/bin/$app"
install -Dm644 packaging/linux/$id.desktop "$root/share/applications/$id.desktop"
install -Dm644 packaging/icons/icon.svg "$root/share/icons/hicolor/scalable/apps/$id.svg"
for size in 32 64 128 256 512; do
    install -Dm644 "packaging/icons/icon-$size.png" "$root/share/icons/hicolor/${size}x$size/apps/$id.png"
done
install -Dm644 -t "$root/share/doc/$app" README.md THIRD_PARTY.md
install -Dm644 -t "$root/share/doc/$app/docs" docs/*.md
install -Dm644 ../../LICENSES/AGPL-3.0-or-later.txt "$root/share/doc/$app/LICENSE"
for license in crates/desktop/assets/licenses/*; do
    install -Dm644 "$license" "$root/share/doc/$app/licenses/$(basename "$license")"
done
node scripts/licenses.mjs "$root/share/doc/$app/licenses/third-party.txt" >/dev/null
tar -C "$out" --owner=0 --group=0 -czf "$root.tar.gz" "$(basename "$root")"
echo "$root.tar.gz"

if command -v dpkg-deb >/dev/null; then
    deb=$out/deb
    mkdir -p "$deb/DEBIAN" "$deb/usr"
    cp -r "$root/bin" "$root/share" "$deb/usr/"
    case $arch in x86_64) debarch=amd64 ;; aarch64) debarch=arm64 ;; *) debarch=$arch ;; esac
    cat > "$deb/DEBIAN/control" <<CONTROL
Package: $app
Version: $version
Architecture: $debarch
Section: editors
Priority: optional
Maintainer: Aevora contributors
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Depends: libc6 (>= $(objdump -T "$root/bin/$app" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1 | cut -d_ -f2)), libgl1, libegl1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0
Recommends: libwayland-client0, libwayland-egl1, xdg-desktop-portal
Description: Notes, tasks, calendar and an infinite canvas
 A local desktop app. Everything stays in a folder of plain files.
CONTROL
    file=$out/${app}_${version}_$debarch.deb
    dpkg-deb --root-owner-group --build "$deb" "$file" >/dev/null
    echo "$file"
fi
