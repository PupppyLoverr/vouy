#!/usr/bin/env bash
# Collects the licences of everything inside the programs into one folder.
#   scripts/licenses.sh <folder>
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="${1:?folder}"
mkdir -p "$OUT"
cp ../LICENSE "$OUT/LICENSE.txt"
cp ../LICENSES/*.txt "$OUT/"
ls third_party/ffmpeg/*/licenses/*.txt >/dev/null || { echo "The licences of FFmpeg are missing. Run scripts/build-ffmpeg.sh first." >&2; exit 1; }
# With builds for several systems the texts are the same.
for f in third_party/ffmpeg/*/licenses/*.txt; do cp "$f" "$OUT/"; done
cp packaging/THIRD-PARTY.md "$OUT/" 2>/dev/null || true
# Windows and macOS do not tell upper from lower case in file names, so a second Geist gets its crate in front.
find crates -path '*/licenses/*' -type f | sort | while read -r f; do
  name="$(basename "$f")"
  [ -z "$(find "$OUT" -iname "$name")" ] || name="$(echo "$f" | cut -d/ -f2)-$name"
  cp "$f" "$OUT/$name"
done
cargo metadata --format-version 1 --locked 2>/dev/null | python3 -c '
import json, pathlib, sys
out = pathlib.Path(sys.argv[1])
packages = sorted((p for p in json.load(sys.stdin)["packages"] if p["source"]), key=lambda p: p["name"])
with open(out / "RUST-CRATES.txt", "w", encoding="utf-8") as f:
    f.write("Rust libraries in V-O-U-Y VIDEO\n\n")
    texts = {}
    for p in packages:
        f.write("%s %s  %s  %s\n" % (p["name"], p["version"], p["license"] or "see its licence file", p["repository"] or ""))
        folder = pathlib.Path(p["manifest_path"]).parent
        for file in sorted(folder.glob("LICEN[CS]E*")) + sorted(folder.glob("COPYING*")):
            if file.is_file():
                texts.setdefault(file.read_text("utf-8", "replace").strip(), []).append("%s %s" % (p["name"], p["version"]))
    for text, names in texts.items():
        f.write("\n\n" + "=" * 100 + "\n" + ", ".join(names) + "\n\n" + text + "\n")
' "$OUT"
