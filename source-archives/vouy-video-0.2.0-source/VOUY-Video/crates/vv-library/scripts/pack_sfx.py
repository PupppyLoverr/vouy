#!/usr/bin/env python3
"""Packs the Wyzowl SFX Kit (CC0) as Opus into data/sfx.pack.

    npm pack @fastmotion/sfx@0.7.0 && tar xf fastmotion-sfx-0.7.0.tgz
    python3 -I scripts/pack_sfx.py package

Layout: "VVSFX1\\n", the length of the list as a little-endian u32, the list as JSON, then the Ogg Opus files one after another.
Needs ffmpeg with libopus.
"""

import concurrent.futures as futures
import json
import pathlib
import struct
import subprocess
import sys

BITRATE = "82k"


def encode(path):
    args = ["ffmpeg", "-v", "error", "-nostdin", "-i", str(path), "-map", "0:a:0", "-map_metadata", "-1"]
    args += ["-fflags", "+bitexact", "-flags:a", "+bitexact", "-c:a", "libopus", "-b:a", BITRATE, "-vbr", "on", "-f", "ogg", "pipe:1"]
    return subprocess.run(args, check=True, stdout=subprocess.PIPE).stdout


def main():
    kit = pathlib.Path(sys.argv[1])
    data = pathlib.Path(__file__).resolve().parent.parent / "data"
    source = json.loads((kit / "sounds.json").read_text())
    titles = {c["id"]: c.get("name", c["id"]) for c in source["categories"]} if source["categories"] and isinstance(source["categories"][0], dict) else {}
    sounds = source["sounds"]
    for s in sounds:
        path = (kit / s["file"]).resolve()
        if not path.is_relative_to(kit.resolve()):
            sys.exit(f"{s['id']} points outside the kit")
    with futures.ThreadPoolExecutor(2) as pool:
        files = list(pool.map(lambda s: encode(kit / s["file"]), sounds))
    listing, at = [], 0
    for s, f in zip(sounds, files):
        listing.append({
            "id": s["id"], "name": s["name"], "category": titles.get(s["category"], s["category"]), "tags": s["tags"], "about": s["description"],
            "use": s.get("useFor", []), "seconds": round(s["duration"], 4), "hit": round((s.get("sync") or {}).get("at", 0.0), 4), "lufs": s["level"]["lufs"],
            "at": at, "size": len(f),
        })
        at += len(f)
    head = json.dumps({"source": source["source"], "sounds": listing}, separators=(",", ":"), ensure_ascii=False).encode()
    data.mkdir(exist_ok=True)
    (data / "sfx.pack").write_bytes(b"VVSFX1\n" + struct.pack("<I", len(head)) + head + b"".join(files))
    (data / "SFX-LICENSE.txt").write_text((kit / "LICENSE-SOUNDS").read_text())
    print(f"{len(sounds)} sounds, {len(head) / 1e3:.0f} kB of names, {at / 1e6:.2f} MB of sound")


main()
