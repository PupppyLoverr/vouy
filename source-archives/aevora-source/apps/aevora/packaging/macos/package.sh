#!/usr/bin/env bash
# Builds Aevora.app and packs it as a .dmg. Run it on a Mac with Xcode's
# command line tools.
# Usage: packaging/macos/package.sh [arm64|x86_64|universal] [--no-build]
set -euo pipefail

cd "$(dirname "$0")/../.."
app=aevora
name=Aevora
id=uy.vo.aevora
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=target/package
arch=$(uname -m)
build=yes
for word in "$@"; do
    case $word in
        arm64 | x86_64 | universal) arch=$word ;;
        --no-build) build=no ;;
        *) echo "Usage: $0 [arm64|x86_64|universal] [--no-build]" >&2; exit 2 ;;
    esac
done
[[ $(uname -s) == Darwin ]] || { echo "This script needs a Mac." >&2; exit 1; }
case $arch in
    arm64) targets=(aarch64-apple-darwin) ;;
    x86_64) targets=(x86_64-apple-darwin) ;;
    universal) targets=(aarch64-apple-darwin x86_64-apple-darwin) ;;
esac

export MACOSX_DEPLOYMENT_TARGET=11.0
programs=()
for target in "${targets[@]}"; do
    [[ $build == no ]] || cargo build --release --locked -p desktop --bin $app --target "$target"
    programs+=("${CARGO_TARGET_DIR:-target}/$target/release/$app")
done

work=$out/macos-$arch
bundle=$work/$name.app
inside=$bundle/Contents
rm -rf "$work"
mkdir -p "$inside/MacOS" "$inside/Resources/licenses" "$work/icon.iconset"
lipo -create "${programs[@]}" -output "$inside/MacOS/$app"
chmod 755 "$inside/MacOS/$app"
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$inside/Info.plist"
plutil -lint "$inside/Info.plist" >/dev/null

for size in 16 32 128 256; do
    cp packaging/icons/icon-$size.png "$work/icon.iconset/icon_${size}x$size.png"
    cp packaging/icons/icon-$((size * 2)).png "$work/icon.iconset/icon_${size}x$size@2x.png"
done
cp packaging/icons/icon-512.png "$work/icon.iconset/icon_512x512.png"
iconutil --convert icns --output "$inside/Resources/$name.icns" "$work/icon.iconset"
rm -r "$work/icon.iconset"

cp ../../LICENSES/AGPL-3.0-or-later.txt "$inside/Resources/licenses/$name-AGPL-3.0.txt"
cp THIRD_PARTY.md crates/desktop/assets/licenses/*.txt "$inside/Resources/licenses/"
for target in "${targets[@]}"; do
    node scripts/licenses.mjs "$inside/Resources/licenses/libraries-${target%%-*}.txt" "$target" >/dev/null
done

# Ad hoc: it runs on Apple chips, but nobody vouches for it. No notarization.
codesign --force --sign - --identifier $id "$bundle"
codesign --verify --strict "$bundle"

ln -s /Applications "$work/Applications"
cp packaging/macos/read-me.txt "$work/Read me.txt"
dmg=$out/$app-$version-macos-$arch.dmg
hdiutil create -quiet -volname "$name" -srcfolder "$work" -ov -format UDZO "$dmg"
echo "$dmg"
