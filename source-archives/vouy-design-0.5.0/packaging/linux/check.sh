#!/usr/bin/env bash
# Checks the Linux packages in dist/ in throwaway folders, without root and without a window.
# Usage: packaging/linux/check.sh
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
DIST="$ROOT/dist"
VERSION="$(grep -m1 '^version' "$ROOT/app/Cargo.toml" | cut -d'"' -f2)"
ARCH="$(uname -m)"
NAME="vouy-design-$VERSION-linux-$ARCH"
WORK="$(mktemp -d)"
trap 'rm -rf "${WORK:?}"' EXIT
# The AppImage leaves an unpacked copy in TMPDIR.
export TMPDIR="$WORK" HOME="$WORK/home" XDG_DATA_HOME="" XDG_CONFIG_HOME=""
unset PREFIX
mkdir -p "$HOME/Documents"
cd "$HOME"

fail() { printf 'Failed: %s\n' "$*" >&2; exit 1; }
ok() { printf 'ok  %s\n' "$*"; }

# Makes a design with the tools for agents, and reads and exports it again.
works() {
  local name="$1" out="$WORK/out-$1" design="$WORK/out-$1/a design.vouydesign"
  shift
  local -x VOUY_DESIGN_HOME="$out/app"
  mkdir -p "$out"
  [ "$("$@" --version)" = "vouy-design $VERSION" ] || fail "$name --version"
  printf '%s\n' \
    '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"check","version":"1"}}}' \
    '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
    '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"design_create","arguments":{"file":"a design.vouydesign"}}}' \
    '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"design_add","arguments":{"file":"a design.vouydesign","kind":"text","text":"Ab","x":8,"y":8}}}' | "$@" mcp --root "$out" > "$out/mcp.log"
  [ -f "$design" ] || fail "$name mcp made no design: $(tail -n1 "$out/mcp.log")"
  "$@" check "$design" >/dev/null || fail "$name check"
  for kind in png svg pdf; do "$@" export "$design" --to "$out/x.$kind" >/dev/null || fail "$name export $kind"; done
  [ "$(head -c4 "$out/x.png" | tail -c3)" = PNG ] || fail "$name png"
  grep -q '<svg' "$out/x.svg" || fail "$name svg"
  [ "$(head -c4 "$out/x.pdf")" = %PDF ] || fail "$name pdf"
  ok "$name: version, mcp, check, export"
}

tar_install() { "$WORK/$NAME/install.sh" "$@"; }
run_install() { sh "$RUN" "$@"; }
unpack_deb() { dpkg-deb -x "$1" "$2"; }
unpack_rpm() { mkdir -p "$2" && (cd "$2" && rpm2cpio "$1" | cpio -id --quiet); }

# A folder like that of someone who has other programs and designs there.
person() {
  mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/vouy-design/recovery" "$HOME/.config/vouy-design"
  echo other > "$HOME/.local/bin/other"
  printf '[Desktop Entry]\nType=Application\nName=Other\nExec=other\n' > "$HOME/.local/share/applications/other.desktop"
  echo keep > "$HOME/.local/share/vouy-design/recovery/kept"
  echo '{}' > "$HOME/.config/vouy-design/prefs.json"
  echo keep > "$HOME/Documents/mine.vouydesign"
}

snapshot() { (cd "$HOME" && find . -type f ! -name '*.cache' | LC_ALL=C sort | xargs -d '\n' sha256sum); }

# Installs with $2, checks the result, installs over an older one, and removes it with $3.
installs() {
  local name="$1" install="$2" remove="$3" before bin="$HOME/.local/bin/vouy-design" desktop="$HOME/.local/share/applications/uy.vo.design.desktop"
  person
  before="$(snapshot)"
  $install >/dev/null || fail "$name install"
  works "$name" "$bin"
  grep -qx "Exec=\"$bin\" %f" "$desktop" || fail "$name desktop entry"
  if command -v desktop-file-validate >/dev/null; then desktop-file-validate "$desktop" || fail "$name desktop entry"; fi
  if command -v update-mime-database >/dev/null; then
    grep -q 'application/x-vouydesign:\*.vouydesign' "$HOME/.local/share/mime/globs" || fail "$name file type"
  fi
  printf '#!/bin/sh\necho old\n' > "$bin"
  echo old > "$HOME/.local/share/doc/vouy-design/gone-in-the-new-version"
  $install >/dev/null || fail "$name update"
  [ "$("$bin" --version)" = "vouy-design $VERSION" ] || fail "$name update kept the old program"
  [ ! -e "$HOME/.local/share/doc/vouy-design/gone-in-the-new-version" ] || fail "$name update kept an old file"
  $remove >/dev/null || fail "$name uninstall"
  [ "$(snapshot | grep -v '/.local/share/mime/')" = "$before" ] || { diff <(echo "$before") <(snapshot) >&2 || true; fail "$name uninstall left or took files"; }
  $remove >/dev/null || fail "$name second uninstall"
  ok "$name: install, update, uninstall"
}

TAR="$DIST/$NAME.tar.gz" RUN="$DIST/$NAME.run" IMAGE="$DIST/vouy-design-$ARCH.AppImage"
DEB="$(find "$DIST" -name "vouy-design_${VERSION}_*.deb" | head -n1)" RPM="$DIST/vouy-design-$VERSION-1.$ARCH.rpm"
tested=0

if [ -f "$TAR" ]; then
  tar -xzf "$TAR" -C "$WORK"
  works "tar" "$WORK/$NAME/bin/vouy-design"
  installs "tar install.sh" tar_install "tar_install --uninstall"
  tested=$((tested + 1))
fi
if [ -f "$RUN" ]; then
  sh "$RUN" --help | grep -q -- --uninstall || fail "run --help"
  if sh "$RUN" --nonsense >/dev/null 2>&1; then fail "run takes any option"; fi
  installs "run" run_install "run_install --uninstall"
  head -c -1000 "$RUN" > "$WORK/cut.run"
  if sh "$WORK/cut.run" >/dev/null 2>"$WORK/cut.log"; then fail "a damaged run file installs"; fi
  grep -q damaged "$WORK/cut.log" || fail "a damaged run file does not say so"
  [ ! -e "$HOME/.local/bin/vouy-design" ] || fail "a damaged run file left a program"
  mkdir "$WORK/with space"
  sh "$RUN" --extract "$WORK/with space" >/dev/null || fail "run --extract"
  PREFIX="$WORK/with space/prefix" "$WORK/with space/$NAME/install.sh" >/dev/null || fail "install below a folder with a space"
  [ "$("$WORK/with space/prefix/bin/vouy-design" --version)" = "vouy-design $VERSION" ] || fail "run below a folder with a space"
  ok "run: help, damaged file, extract, other folder"
  tested=$((tested + 1))
fi
if [ -f "$DEB" ]; then
  unpack_deb "$DEB" "$WORK/deb"
  works "deb" "$WORK/deb/usr/bin/vouy-design"
  tested=$((tested + 1))
fi
if [ -f "$RPM" ] && command -v rpm2cpio >/dev/null && command -v cpio >/dev/null; then
  unpack_rpm "$RPM" "$WORK/rpm"
  works "rpm" "$WORK/rpm/usr/bin/vouy-design"
  tested=$((tested + 1))
fi
if [ -f "$IMAGE" ]; then
  works "AppImage" env APPIMAGE_EXTRACT_AND_RUN=1 "$IMAGE"
  (cd "$WORK" && "$IMAGE" --appimage-extract >/dev/null) || fail "AppImage extract"
  works "AppImage unpacked" "$WORK/squashfs-root/AppRun"
  tested=$((tested + 1))
fi
[ "$tested" -gt 0 ] || fail "there are no packages in $DIST. Run packaging/build.sh first"
ok "$tested packages"
