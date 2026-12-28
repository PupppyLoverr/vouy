#!/bin/bash
# Adds Tabler outline icons to assets/icons with the 1.6 line the app uses.
# Usage: scripts/add-icons.sh <unpacked @tabler/icons package> name [name ...]
# A name may be written as from=to to rename it. "filled/<name>" takes the filled version.
# Licence: the icons this script adds are Tabler Icons, MIT (assets/licenses/tabler-icons-MIT.txt).
# Three icons are not from Tabler and are not made by this script: menu, busy-ring and busy-arc were drawn for this
# program in the same style and are under its licence, AGPL-3.0-or-later (assets/icons/OWN-ICONS.txt).
set -e
src=$1; shift
out="$(cd "$(dirname "$0")/.." && pwd)/assets/icons"
for n in "$@"; do
  from=${n%%=*}; to=${n##*=}
  case $from in filled/*) f="$src/icons/$from.svg"; to=${to#filled/}; ;; *) f="$src/icons/outline/$from.svg" ;; esac
  [ -f "$f" ] || { echo "no icon called $from" >&2; continue; }
  tr '\n' ' ' < "$f" | sed -E 's/<!--.*-->//; s/ class="[^"]*"//; s/<path stroke="none" d="M0 0h24v24H0z" fill="none" *\/>//; s/stroke-width="2"/stroke-width="1.6"/; s/currentColor/#000/g; s/ +/ /g; s/> </></g; s/ \/>/\/>/g; s/^ //' > "$out/$to.svg"
done
