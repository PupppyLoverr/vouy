#!/usr/bin/env bash
# Builds the Windows release with MinGW-w64 and packs it as a .zip.
# Usage: packaging/windows/package.sh [--no-build]
set -euo pipefail

cd "$(dirname "$0")/../.."
app=aevora
arch=x86_64
target=$arch-pc-windows-gnu
tools=$arch-w64-mingw32
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=target/package
built=${CARGO_TARGET_DIR:-target}/$target/release/$app.exe

for tool in "${WINDRES:-$tools-windres}" "$tools-objdump" zip node; do
    command -v "$tool" >/dev/null || { echo "$tool is needed and was not found." >&2; exit 1; }
done
[[ "${1:-}" == "--no-build" ]] || cargo build --release --locked -p desktop --bin $app --target $target

about=$("$tools-objdump" -p "$built")
grep -q "Windows GUI" <<<"$about" || { echo "$built would open a terminal." >&2; exit 1; }
"$tools-objdump" -h "$built" | grep -q '\.rsrc' || { echo "$built has no icon." >&2; exit 1; }
if grep -iE 'DLL Name: (libgcc|libstdc|libwinpthread)' <<<"$about"; then
    echo "$built needs a file of the compiler that Windows does not have." >&2
    exit 1
fi

name=$app-$version-windows-$arch
root=$out/$name
rm -rf "$root" "$root.zip"
install -Dm755 "$built" "$root/$app.exe"
# Notepad shows files with the line ends of Windows best.
text() { mkdir -p "$(dirname "$2")" && sed 's/\r$//; s/$/\r/' "$1" > "$2"; }
text packaging/windows/read-me.txt "$root/Read me.txt"
text ../../LICENSES/AGPL-3.0-or-later.txt "$root/licenses/Aevora AGPL-3.0.txt"
text THIRD_PARTY.md "$root/licenses/Third party.txt"
for license in crates/desktop/assets/licenses/*.txt; do
    text "$license" "$root/licenses/$(basename "$license")"
done
node scripts/licenses.mjs "$out/third-party.txt" $target >/dev/null
text "$out/third-party.txt" "$root/licenses/libraries.txt"
rm "$out/third-party.txt"
(cd "$out" && zip -qrX "$name.zip" "$name")
echo "$root.zip"
