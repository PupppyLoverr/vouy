#!/usr/bin/env bash
# Builds vo.uy Design for Windows (x86_64) on Linux: the program, an installer and a portable zip in dist/.
# Usage: packaging/windows/build-from-linux.sh [--shaders-only]
# D3DCOMPILER_DLL can name a d3dcompiler_47.dll of your own. Without it the one in an
# Electron release is downloaded and checked. It only runs during the build and is not shipped.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
DIST="$ROOT/dist"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
case "$TARGET_DIR" in /*) ;; *) TARGET_DIR="$PWD/$TARGET_DIR" ;; esac
TRIPLE="x86_64-pc-windows-gnu"
CROSS="x86_64-w64-mingw32"
TOOLS="$TARGET_DIR/windows-tools"
SHADERS="$TOOLS/shaders"
VERSION="$(grep -m1 '^version' "$ROOT/app/Cargo.toml" | cut -d'"' -f2)"
ELECTRON="https://github.com/electron/electron/releases/download/v38.2.0/electron-v38.2.0-win32-x64.zip"
DLL_SHA256="289767b49dc8525bce262ea06fee4ef9fced2e131a55b25654ce871c1f0498b2"

say() { printf '%s\n' "$*"; }
fail() { printf 'Error: %s\n' "$*" >&2; exit 1; }
MISSING=()
need() { command -v "$1" >/dev/null || MISSING+=("$1 ($2)"); }

SHADERS_ONLY=no
for arg in "$@"; do
  case "$arg" in
    --shaders-only) SHADERS_ONLY=yes ;;
    *) fail "Unknown argument $arg" ;;
  esac
done

[ "$(uname -s)" = Linux ] || fail "This script runs on Linux. On Windows run packaging/windows/build.ps1"
need cargo "https://rustup.rs"
need zig "Zig 0.17.1, https://ziglang.org/download"
need "$CROSS-gcc" "apt install gcc-mingw-w64-x86-64"
need "$CROSS-windres" "apt install binutils-mingw-w64-x86-64"
need "$CROSS-objdump" "apt install binutils-mingw-w64-x86-64"
need wine "apt install wine wine64, to run the shader compiler"
need makensis "apt install nsis"
need zip "apt install zip"
need unzip "apt install unzip"
need curl "apt install curl"
need python3 "apt install python3"
if [ ${#MISSING[@]} -gt 0 ]; then
  printf 'Missing: %s\n' "${MISSING[@]}" >&2
  fail "Install the tools above and run this again"
fi
[ -d "$(cd "$ROOT" && rustc --print target-libdir --target "$TRIPLE")" ] || fail "The Rust target is missing. Run: rustup target add $TRIPLE"

STAGE="$(mktemp -d)"
trap 'rm -rf "${STAGE:?}"' EXIT
mkdir -p "$DIST" "$TOOLS"

find_compiler() {
  DLL="${D3DCOMPILER_DLL:-$TOOLS/d3dcompiler_47.dll}"
  if [ -n "${D3DCOMPILER_DLL:-}" ]; then
    [ -f "$DLL" ] || fail "D3DCOMPILER_DLL is not a file: $DLL"
    return
  fi
  if [ ! -f "$DLL" ]; then
    say "Downloading the shader compiler (120 MB)"
    curl -fsSL -o "$STAGE/electron.zip" "$ELECTRON" || fail "The download failed. Set D3DCOMPILER_DLL to a d3dcompiler_47.dll"
    unzip -q "$STAGE/electron.zip" d3dcompiler_47.dll -d "$STAGE"
    mv "$STAGE/d3dcompiler_47.dll" "$DLL"
  fi
  echo "$DLL_SHA256  $DLL" | sha256sum --check --status || fail "$DLL is not the expected file. Delete it and run this again"
}

# gpui needs compiled shaders, and fxc.exe is only there on Windows.
build_shaders() {
  local crate source stamp name file
  crate="$(cd "$ROOT" && cargo metadata --locked --format-version 1 | python3 -c '
import json, sys
print(next(p["manifest_path"] for p in json.load(sys.stdin)["packages"] if p["name"] == "gpui_renderer_d3d11"))')"
  source="$(dirname "$crate")/src/shaders.hlsl"
  find_compiler
  stamp="$(cat "$source" "$HERE/tools/shaders.c" "$DLL" | sha256sum | cut -d' ' -f1)"
  if [ "$(cat "$SHADERS/stamp" 2>/dev/null || true)" != "$stamp" ]; then
    say "Compiling the shaders"
    mkdir -p "$SHADERS" "$STAGE/shaders"
    "$CROSS-gcc" -O1 -Wall -static -o "$STAGE/shaders/shaders.exe" "$HERE/tools/shaders.c"
    cp "$source" "$STAGE/shaders/shaders.hlsl"
    cp "$DLL" "$STAGE/shaders/d3dcompiler_47.dll"
    mkdir "$STAGE/shaders/out"
    # Wine 9 of Debian and Ubuntu crashes without this folder, which containers do not have.
    local run
    run="/run/user/$(id -u)"
    if [ ! -d "$run" ] && ! install -d -m700 "$run" 2>/dev/null; then fail "Wine needs the folder $run. Create it with mode 700"; fi
    # A wine folder of its own, so that nobody's wine settings are read or changed.
    (
      cd "$STAGE/shaders"
      export WINEPREFIX="$STAGE/wine" WINEDEBUG=-all WINEDLLOVERRIDES="d3dcompiler_47=n;mscoree,mshtml,winemenubuilder.exe="
      unset DISPLAY WAYLAND_DISPLAY
      code=0
      wine shaders.exe d3dcompiler_47.dll shaders.hlsl out </dev/null || code=$?
      wineserver -w || true
      exit "$code"
    ) || fail "The shaders did not compile"
    cp "$STAGE"/shaders/out/* "$SHADERS/"
  fi
  for name in quad opaque_quad shadow path_tile underline monochrome_sprite subpixel_sprite polychrome_sprite; do
    for file in "$SHADERS/${name}_vs.cso" "$SHADERS/${name}_ps.cso"; do
      if [ ! -s "$file" ] || [ "$(head -c4 "$file")" != DXBC ]; then fail "$file is not a compiled shader"; fi
    done
  done
  echo "$stamp" > "$SHADERS/stamp"
  say "16 shaders in $SHADERS"
}

build_program() {
  say "Building vo.uy Design $VERSION for Windows"
  (
    cd "$ROOT"
    export GPUI_SHADERS_DIR="$SHADERS"
    export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$CROSS-gcc"
    export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-C target-feature=+crt-static"
    export RC_x86_64_pc_windows_gnu="$HERE/tools/windres.sh"
    cargo build --release --locked -p vouy-design --target "$TRIPLE" --target-dir "$TARGET_DIR"
  )
  BIN="$TARGET_DIR/$TRIPLE/release/vouy-design.exe"
  check_program
}

check_program() {
  local headers dll
  headers="$("$CROSS-objdump" -p "$BIN")"
  grep -q 'Subsystem.*Windows GUI' <<<"$headers" || fail "The program would open a console window"
  python3 -c 'import sys; sys.exit(open(sys.argv[1], "rb").read() not in open(sys.argv[2], "rb").read())' "$HERE/vouy-design.manifest" "$BIN" ||
    fail "The manifest in the program is an old one. Run: cargo clean --release --target $TRIPLE -p gpui"
  for dll in $(sed -n 's/^\s*DLL Name: //p' <<<"$headers" | tr '[:upper:]' '[:lower:]'); do
    case "$dll" in
      libgcc*|libstdc*|libwinpthread*|d3dcompiler*) fail "The program needs $dll, which Windows does not have" ;;
    esac
  done
}

licenses() {
  mkdir -p "$1"
  cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$1/"
  cp "$ROOT"/LICENSES/*.txt "$1/"
  cp "$ROOT"/app/assets/licenses/*.txt "$1/"
  cp "$ROOT/vendor/desigma/LICENSE-MIT" "$1/desigma-MIT.txt"
  cp "$ROOT/vendor/desigma/LICENSE-APACHE" "$1/desigma-Apache-2.0.txt"
  cp "$ROOT/vendor/desigma/fonts/assets/inter/OFL.txt" "$1/inter-OFL.txt"
  # Parts of the C runtime are linked in.
  cp "$HERE/mingw-w64.txt" "$1/mingw-w64.txt"
}

build_installer() {
  local out="$DIST/vouy-design-$VERSION-windows-x86_64-setup.exe" file
  # The uninstaller removes these by name, so files that someone else put there stay.
  for file in "$STAGE"/files/licenses/*; do
    # shellcheck disable=SC2016 # These are names of NSIS.
    printf 'Delete "$INSTDIR\\licenses\\%s"\n' "$(basename "$file")"
  done > "$STAGE/licenses.nsh"
  makensis -V2 -WX -NOCD "-DVERSION=$VERSION" "-DFILES=$STAGE/files" "-DLICENSES=$STAGE/licenses.nsh" \
    "-DICON=$ROOT/app/assets/icon/vouy-design.ico" "-DWIZARD=$HERE/wizard.bmp" "-DOUT=$out" "$HERE/vouy-design.nsi"
  say "$out"
}

build_zip() {
  local name="vouy-design-$VERSION-windows-x86_64"
  cp -r "$STAGE/files" "$STAGE/$name"
  cp "$HERE/portable.txt" "$STAGE/$name/README.txt"
  (cd "$STAGE" && zip -qr9 portable.zip "$name")
  mv "$STAGE/portable.zip" "$DIST/$name-portable.zip"
  say "$DIST/$name-portable.zip"
}

build_shaders
if [ "$SHADERS_ONLY" = yes ]; then exit; fi
build_program
mkdir -p "$STAGE/files"
cp "$BIN" "$STAGE/files/vouy-design.exe"
licenses "$STAGE/files/licenses"
cp "$BIN" "$DIST/vouy-design.exe"
say "$DIST/vouy-design.exe"
build_installer
build_zip
