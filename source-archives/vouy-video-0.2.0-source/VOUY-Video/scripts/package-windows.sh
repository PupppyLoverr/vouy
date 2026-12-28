#!/usr/bin/env bash
# Builds the Windows release on Linux and puts a portable zip and an installer into dist/.
# vouy-video.exe is the whole program. vouy-video-mcp.exe is a small starter for it that can talk to a terminal (vv-launch).
#
#   scripts/package-windows.sh               build everything, then package
#   scripts/package-windows.sh --bin <dir>   package the two .exe files in <dir>, for example after signing them
#
# Needs: rustup target add x86_64-pc-windows-gnu; gcc-mingw-w64-x86-64, g++-mingw-w64-x86-64, nsis, zip.
set -euo pipefail
cd "$(dirname "$0")/.."
HERE="$PWD"
TRIPLE=x86_64-pc-windows-gnu
MINGW=x86_64-w64-mingw32
VERSION="$(sed -n '/\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
TARGET="$(realpath -m "${CARGO_TARGET_DIR:-target}")"
BIN=""
[ "${1:-}" != --bin ] || BIN="$(realpath "${2:?folder}")"
for t in $MINGW-gcc $MINGW-windres $MINGW-objdump $MINGW-strip makensis zip; do
  command -v "$t" >/dev/null || { echo "$t is missing. On Debian or Ubuntu: apt install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64 nsis zip" >&2; exit 1; }
done

ROOT="$(mktemp -d)"
trap 'rm -rf "$ROOT"' EXIT

resource() { # file about manifest: icon and version of one program
  local out="$ROOT/${1%.exe}" numbers="${VERSION%%-*}"
  sed -e "s/@FILE@/$1/; s/@ABOUT@/$2/; s/@VERSION@/$VERSION/; s/@V@/${numbers//./,}/; s/@MANIFEST@/${3:-}/" packaging/windows/app.rc.in > "$out.rc"
  $MINGW-windres -I packaging/windows -O coff "$out.rc" "$out.res.o"
}

signed() { $MINGW-objdump -p "$1" | awk '/^Entry 4 /{s = $4 != "00000000"} END {exit !s}'; }

if [ -z "$BIN" ]; then
  [ -f third_party/ffmpeg/windows-x86_64/.done-licenses ] || scripts/build-ffmpeg.sh windows-x86_64

  # GPUI's shaders were compiled ahead of time. They must belong to the GPUI that is about to be built.
  ${CARGO:-cargo} fetch --locked --target $TRIPLE
  GPUI="$(sed -n '/^name = "gpui_renderer_d3d11"/{n;s/version = "\(.*\)"/\1/p;}' Cargo.lock)"
  HLSL="$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/gpui_renderer_d3d11-"$GPUI"/src/shaders.hlsl | head -1)"
  grep -q "$(sha256sum < "$HLSL" | cut -d' ' -f1)" packaging/windows/shaders/VERSION || {
    echo "The shaders in packaging/windows/shaders are not from GPUI $GPUI. Run scripts/build-windows-shaders.sh." >&2; exit 1; }
  export GPUI_SHADERS_DIR="${GPUI_SHADERS_DIR:-$HERE/packaging/windows/shaders}"
  export VV_FFMPEG_DIR="${VV_FFMPEG_DIR:-$HERE/third_party/ffmpeg/windows-x86_64}"

  # GPUI brings the manifest of the desktop app: sharp on every screen, and today's look for dialogs.
  resource vouy-video.exe "V-O-U-Y VIDEO"
  resource vouy-video-mcp.exe "V-O-U-Y VIDEO command line and MCP server" '1 24 "cli.manifest"'
  ${CARGO:-cargo} rustc --profile compact --locked --target $TRIPLE -p vv-desktop --bin vouy-video -- \
    -C link-arg="$ROOT/vouy-video.res.o" -C link-arg=-Wl,--subsystem,windows
  ${CARGO:-cargo} rustc --profile compact --locked --target $TRIPLE -p vv-launch --bin vv-launch -- -C link-arg="$ROOT/vouy-video-mcp.res.o"
  BIN="$ROOT/bin"
  mkdir "$BIN"
  cp "$TARGET/$TRIPLE/compact/vouy-video.exe" "$BIN/"
  cp "$TARGET/$TRIPLE/compact/vv-launch.exe" "$BIN/vouy-video-mcp.exe"
fi

APP="$ROOT/V-O-U-Y-VIDEO-$VERSION-windows-x86_64"
mkdir -p "$APP/licenses" dist
for exe in vouy-video.exe vouy-video-mcp.exe; do
  cp "$BIN/$exe" "$APP/"
  signed "$APP/$exe" || $MINGW-strip "$APP/$exe" # stripping would break a signature
  # Every DLL has to come with Windows itself. MinGW knows nearly all of those; the named ones are newer (icuuc: Windows 10 1703).
  $MINGW-objdump -p "$APP/$exe" | sed -n 's/^\tDLL Name: //p' | tr 'A-Z' 'a-z' | sort -u > "$ROOT/dlls"
  while read -r dll; do
    case "$dll" in
      libgcc*|libstdc*|libwinpthread*|zlib*|libssp*) ;;
      api-ms-win-*|bcryptprimitives.dll|combase.dll|icuuc.dll|uiautomationcore.dll) continue ;;
      *) [ -e "/usr/$MINGW/lib/lib${dll%.*}.a" ] && continue ;;
    esac
    echo "$exe needs $dll, which does not come with Windows." >&2; exit 1
  done < "$ROOT/dlls"
done
subsystem() { $MINGW-objdump -p "$APP/$1" | sed -n 's/^Subsystem.*(\(.*\))/\1/p'; }
[ "$(subsystem vouy-video.exe)" = "Windows GUI" ] || { echo "vouy-video.exe would open a console window." >&2; exit 1; }
[ "$(subsystem vouy-video-mcp.exe)" = "Windows CUI" ] || { echo "vouy-video-mcp.exe has no console, so agents could not talk to it." >&2; exit 1; }

grep -q PerMonitorV2 "$APP/vouy-video.exe" || { echo "vouy-video.exe has no GPUI manifest, so it would look blurred." >&2; exit 1; }

cp docs/manual.md "$APP/MANUAL.md" 2>/dev/null || true
scripts/licenses.sh "$APP/licenses"
cp /usr/share/doc/mingw-w64-common/copyright "$APP/licenses/mingw-w64-runtime.txt" 2>/dev/null || true

NAME="V-O-U-Y-VIDEO-$VERSION-windows-x86_64"
rm -f "dist/$NAME.zip" "dist/$NAME-setup.exe"
(cd "$ROOT" && zip -q -r -9 "$HERE/dist/$NAME.zip" "$(basename "$APP")")
makensis -V2 -INPUTCHARSET UTF8 -DVERSION="$VERSION" -DAPP="$APP" -DOUT="$HERE/dist/$NAME-setup.exe" packaging/windows/installer.nsi

ls -l "$APP"/*.exe dist/"$NAME"* | awk '{n = split($9, p, "/"); printf "%-52s %6.1f MB\n", p[n], $5/1048576}'
# The installer has Windows keep the program packed (LZX), so its room on the disk is close to the size of the zip.
echo "Unpacked: $(du -sm --apparent-size "$APP" | cut -f1) MB"
[ "$(du -m --apparent-size "dist/$NAME.zip" | cut -f1)" -lt 50 ] || { echo "The app is larger than 50 MB."; exit 1; }
