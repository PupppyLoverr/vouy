#!/bin/sh
# Installs vo.uy Design @VERSION@ for the user who runs it, without root.
# A tar.gz follows after the last line of this script. It holds the program and install.sh.
set -eu

SUM=@SUM@
LINES=@LINES@
NAME=@NAME@

usage() {
  cat <<TEXT
vo.uy Design @VERSION@ for Linux @ARCH@

Usage: sh ${0##*/} [option]

  (no option)    Install, or update an older version
  --uninstall    Remove the program again
  --extract DIR  Only unpack the files into a new folder in DIR
  --help         Show this text

Files go below ~/.local, or below \$PREFIX when it is set. Root is not needed.
Designs and settings are never removed.
Needs: @NEEDS@
TEXT
}

fail() { printf 'Error: %s\n' "$*" >&2; exit 1; }

action=install
case "${1:-}" in
  "") ;;
  --help | -h) usage; exit 0 ;;
  --uninstall) action=uninstall ;;
  --extract) action=extract; [ -d "${2:-}" ] || fail "--extract needs a folder that exists" ;;
  *) usage >&2; fail "Unknown option $1" ;;
esac
if [ "$action" != extract ] && [ "$(id -u)" = 0 ] && [ -n "${SUDO_USER:-}" ]; then
  fail "Run this without sudo. It installs for the user who runs it"
fi
command -v bash >/dev/null || fail "bash is missing"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM
tail -n +"$LINES" "$0" > "$work/files.tar.gz"
found="$(sha256sum "$work/files.tar.gz" | cut -d' ' -f1)"
[ "$found" = "$SUM" ] || fail "This file is damaged. Download it again"
tar -xzf "$work/files.tar.gz" -C "$work"

case "$action" in
  install)
    # This test also fails when the folder is on a disk that is mounted noexec.
    [ -x "$work/$NAME/bin/vouy-design" ] || fail "Programs can not run in $work. Set TMPDIR to another folder and try again"
    bash "$work/$NAME/install.sh"
    ;;
  uninstall) bash "$work/$NAME/install.sh" --uninstall ;;
  extract)
    [ ! -e "$2/$NAME" ] || fail "$2/$NAME exists already"
    mv "$work/$NAME" "$2/"
    echo "Unpacked to $2/$NAME"
    ;;
esac
exit 0
