#!/bin/sh
# The windres that gpui's build script uses. A program can have one manifest, and gpui always
# brings its own, so this compiles vouy-design.manifest in the place of gpui.rc.
here="$(cd "$(dirname "$0")/.." && pwd)" || exit 1
found=no
for arg do
  shift
  case "$arg" in
    *gpui.rc) arg="$here/tools/manifest.rc"; found=yes ;;
  esac
  set -- "$@" "$arg"
done
case "$1$found" in
  -Vno|*yes) exec x86_64-w64-mingw32-windres --include-dir "$here" "$@" ;;
esac
echo "gpui no longer has a gpui.rc. Look at packaging/windows/tools/windres.sh" >&2
exit 1
