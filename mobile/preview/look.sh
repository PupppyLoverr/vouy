#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=${LOOK_OUT:-${TMPDIR:-/tmp}/vouy-look}
mkdir -p "$out"
(cd "$here/../core" && cargo build -q --bin look)
"$here/../core/target/debug/look" "$out" "$@"
node "$here/shoot.js" "$out" "$@"
if [ -n "${DESIGNS:-}" ]; then
  python3 "$here/compare.py" "$out" "$DESIGNS" "$@"
fi
