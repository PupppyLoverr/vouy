#!/usr/bin/env python3
"""Writes docs/reference.md from what the program says about itself.

    scripts/reference-docs.py target/release/vouy-video
"""
import json
import os
import subprocess
import sys
import tempfile
from collections import Counter, defaultdict

PROGRAM = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "target/release/vouy-video")
OUT = os.path.join(os.path.dirname(__file__), "..", "docs", "reference.md")


def call(tool, **arguments):
    with tempfile.TemporaryDirectory() as home:
        env = dict(os.environ, VOUY_VIDEO_HOME=home, VOUY_VIDEO_NO_SOUND="1")
        done = subprocess.run([PROGRAM, "call", tool, json.dumps(arguments)], env=env, capture_output=True, text=True, check=True)
    return json.loads(done.stdout)


def table(of, title, note):
    items = call("catalog", of=of)["items"]
    groups = defaultdict(list)
    for i in items:
        groups[i["category"]].append(i)
    lines = [f"## {title}", "", f"{len(items)}. {note}", ""]
    for name, group in groups.items():
        lines += [f"**{name}**", "", "| Name | For scripts | What it does |", "|---|---|---|"]
        lines += [f"| {i['name']} | `{i['kind']}` | {i['about']} |" for i in group]
        lines.append("")
    return lines


def library():
    page, items = 0, []
    while True:
        got = call("library_search", query="", limit=200, offset=page)
        items += got["items"]
        page += len(got["items"])
        if not got["items"] or page >= got["count"]:
            break
    kinds = defaultdict(Counter)
    for i in items:
        kinds[i["kind"]][i["category"]] += 1
    lines = ["## Library", "", f"{len(items)} things, all free for any use. They are in the program and need no connection.", "", "| Kind | Count | Groups |", "|---|---|---|"]
    for kind, groups in kinds.items():
        lines.append(f"| {kind.replace('_', ' ').capitalize()} | {sum(groups.values())} | {', '.join(f'{g} ({n})' for g, n in groups.most_common())} |")
    return lines + [""]


text = ["# Reference", "", "Everything the program offers by name. This file is written by `scripts/reference-docs.py`.", ""]
text += library()
text += table("effects", "Effects", "Every setting can be animated.")
text += table("transitions", "Transitions", "Between two clips, or at the start or end of one.")
text += table("generators", "Generators", "Clips without a file.")
text += table("audio_effects", "Sound effects", "For clips, tracks and the whole mix.")
open(OUT, "w").write("\n".join(text).rstrip() + "\n")
print(f"wrote {os.path.normpath(OUT)}")
