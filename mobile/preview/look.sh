#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=${LOOK_OUT:-${TMPDIR:-/tmp}/vouy-look}
mkdir -p "$out"
if [ "${1:-}" = all ]; then
  shift
  set -- $(ls "$DESIGNS" | sed -n 's/^x-\(X[A-Za-z0-9]*\)\.png$/\1/p' | sed 's/^XTablet$/XTablet@1194x834/') "$@"
fi
(cd "$here/../core" && cargo build -q --bin look)
printf '%s\0' "$@" | xargs -0 -n 1 -P 4 "$here/../core/target/debug/look" "$out"
node "$here/shoot.js" "$out" "$@"
if [ -n "${DESIGNS:-}" ]; then
  python3 "$here/compare.py" "$out" "$DESIGNS" "$@"
fi
