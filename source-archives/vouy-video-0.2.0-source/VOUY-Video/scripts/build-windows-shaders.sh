#!/usr/bin/env bash
# Compiles GPUI's Direct3D 11 shaders on Linux, without Microsoft's fxc.exe.
#
#   scripts/build-windows-shaders.sh [output-dir]
#
# Only needed after a GPUI update. The results are kept in packaging/windows/shaders, and
# scripts/package-windows.sh stops when they no longer match the GPUI version in Cargo.lock.
# Needs git, bison, flex, mingw-w64 and wine. FLEX can point at a flex that is not on the PATH.
# VV_WORK keeps the vkd3d sources and objects (default: third_party/src/shaders).
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
KEEP="$HERE/packaging/windows/shaders"
OUT="${1:-$KEEP}"
WORK="${VV_WORK:-$HERE/third_party/src/shaders}"
WINE_TAG=wine-11.23
CC=x86_64-w64-mingw32-gcc
mkdir -p "$OUT" "$WORK"

VER="$(sed -n '/^name = "gpui_renderer_d3d11"/{n;s/version = "\(.*\)"/\1/p;}' "$HERE/Cargo.lock")"
CRATE="$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/gpui_renderer_d3d11-"$VER" | head -1)"
HLSL="${VV_HLSL:-$CRATE/src/shaders.hlsl}"

SRC="$WORK/wine-src"; V="$SRC/libs/vkd3d"; S="$V/libs/vkd3d-shader"
if [ ! -f "$WORK/.patched" ]; then
  \rm -rf "$SRC"
  git clone -q --depth 1 --filter=blob:none --sparse --branch "$WINE_TAG" https://github.com/wine-mirror/wine "$SRC" 2>/dev/null
  git -C "$SRC" sparse-checkout set libs/vkd3d include/wine
  patch -s -d "$SRC" -p1 < "$KEEP/vkd3d.patch"
  touch "$WORK/.patched"
fi

B="$WORK/obj"; mkdir -p "$B/gen" "$B/cfg" "$B/inc"
ln -sfn "$SRC/include/wine" "$B/inc/wine"
grep -v STRTO "$V/config.h" > "$B/cfg/config.h"
for f in hlsl preproc; do
  bison -d -Wno-other -o "$B/gen/$f.tab.c" "$S/$f.y"
  "${FLEX:-flex}" -o "$B/gen/$f.yy.c" "$S/$f.l"
done
FLAGS=(-O1 -w -D_WIN32_WINNT=0x0602 -D_USE_MATH_DEFINES -D__D3DX9MATH_INL__ -DWINE_NO_NAMELESS_EXTENSION -DLIBVKD3D_SOURCE -DLIBVKD3D_SHADER_SOURCE
  -I"$B/cfg" -I"$V" -I"$V/include" -I"$V/include/private" -I"$S" -I"$B/gen" -I"$B/inc")
for f in "$V"/libs/vkd3d-common/{debug,error,memory,string}.c "$S"/*.c "$B"/gen/*.c; do
  o="$B/$(basename "$f" .c).o"
  [ "$o" -nt "$f" ] || "$CC" "${FLAGS[@]}" -c "$f" -o "$o"
done
"$CC" -O1 -static -I"$V/include" "$KEEP/hlslc.c" "$B"/*.o -o "$WORK/hlslc.exe"

export WINEPREFIX="${WINEPREFIX:-$WORK/prefix}" WINEDEBUG="${WINEDEBUG:--all}" WINEDLLOVERRIDES="mscoree,mshtml="
cp "$HLSL" "$WORK/shaders.hlsl"
cd "$WORK"
for m in quad opaque_quad shadow path_tile underline monochrome_sprite subpixel_sprite polychrome_sprite; do
  for st in vertex:vs fragment:ps; do
    s="${st#*:}"; o="${m}_$s"
    wine hlslc.exe shaders.hlsl "${m}_${st%:*}" "${s}_4_1" "$o.cso"
    wine hlslc.exe -d "$o.cso" > "$o.asm"
    # Wine draws without these two, real Windows does not have to.
    if grep -q dcl_resource_structured "$o.asm" && ! grep -q enableRawAndStructuredBuffers "$o.asm"; then echo "$o lacks the structured buffer flag" >&2; exit 1; fi
    if grep position "$o.asm" | grep dcl_input_ps | grep -vq "linear noperspective"; then echo "$o interpolates the position the wrong way" >&2; exit 1; fi
    [ "$(head -c4 "$o.cso")" = DXBC ] || { echo "$o.cso is not a shader" >&2; exit 1; }
    cp "$o.cso" "$OUT/"
  done
done
{ echo "gpui_renderer_d3d11 $VER"; echo "shaders.hlsl sha256 $(sha256sum < "$HLSL" | cut -d' ' -f1)"; echo "compiler vkd3d-shader $(sed -n 's/#define PACKAGE_VERSION "\(.*\)"/\1/p' "$V/config.h") from $WINE_TAG"; } > "$OUT/VERSION"
cat "$OUT/VERSION"; du -ch "$OUT"/*.cso | tail -1
