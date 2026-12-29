#!/usr/bin/env bash
# Makes the Aevora setup from the finished Windows zip.
# Usage: aevora-setup.sh aevora-VERSION-windows-x86_64.zip OUTPUT_FOLDER
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
zip="$(realpath "$1")"; out="$(realpath "$2")"
name="$(basename "$zip" .zip)"; version="${name#aevora-}"; version="${version%%-*}"
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
unzip -q "$zip" -d "$work"
python3 -I - "$work/$name/aevora.exe" "$work/icon.ico" <<'PY'
# The icon of the installer is the one inside the program.
import struct, sys
b = open(sys.argv[1], "rb").read()
at = b.find(b"\x89PNG"); pics = []
while at >= 0:
    end = b.find(b"IEND\xaeB`\x82", at) + 8
    w, h = struct.unpack(">II", b[at + 16:at + 24])
    if w == h and w in (16, 24, 32, 48, 64, 128, 256) and w not in [p[0] for p in pics]: pics.append((w, b[at:end]))
    at = b.find(b"\x89PNG", end)
assert pics, "no icon"
off = 6 + 16 * len(pics); head = struct.pack("<HHH", 0, 1, len(pics)); body = b""
for w, p in sorted(pics):
    head += struct.pack("<BBBBHHII", w % 256, w % 256, 0, 0, 1, 32, len(p), off + len(body)); body += p
open(sys.argv[2], "wb").write(head + body)
PY
for f in "$work/$name"/licenses/*; do printf 'Delete "$INSTDIR\\licenses\\%s"\n' "$(basename "$f")"; done > "$work/licenses.nsh"
makensis -V2 -WX -NOCD "-DVERSION=$version" "-DAPP=$work/$name" "-DICON=$work/icon.ico" "-DLICENSES=$work/licenses.nsh" "-DOUT=$out/$name-setup.exe" "$here/aevora.nsi"
ls -l "$out/$name-setup.exe"
