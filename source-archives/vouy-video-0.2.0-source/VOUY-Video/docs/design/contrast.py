#!/usr/bin/env python3
"""Checks the colours of version 2 and prints every contrast number stated in docs/design.md, section 2.

Run: python3 docs/design/contrast.py
It reads tokens.css beside it, the one source of values, so it cannot drift from the design. It stops with an
error if a rule of section 2.3 is broken. The formula is the one in crates/vv-desk-base/src/theme.rs (relative
luminance, lighter + 0.05 over darker + 0.05). Text needs 4.5, a mark that is not text needs 3.0. The wave of a
sound clip is the content of the clip, as the small pictures are of a picture clip: its numbers are printed and
not held to a rule (section 2.3 says which of them are low)."""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
SURFACES = ["stage", "bg", "lane", "pop", "blk", "raise"]          # every surface that text rests on
KINDS = ["picture", "title", "caption", "look", "voice", "music", "sound"]
TEXT, MARK = 4.5, 3.0


def read_tokens(path):
    css = open(path, encoding="utf-8").read()
    css = re.sub(r"/\*.*?\*/", "", css, flags=re.S)
    dark = re.search(r":root\s*\{(.*?)\}", css, re.S).group(1)
    light = re.search(r"\.light\s*\{(.*?)\}", css, re.S).group(1)
    pick = lambda block: {m.group(1): m.group(2).strip() for m in re.finditer(r"--([a-z0-9-]+)\s*:\s*([^;]+);", block)}
    d = pick(dark)
    l = dict(d)
    l.update(pick(light))
    return d, l


def rgb(value, tokens=None):
    value = value.strip()
    m = re.fullmatch(r"var\(--([a-z0-9-]+)\)", value)
    if m:
        return rgb(tokens[m.group(1)], tokens)
    m = re.fullmatch(r"#([0-9a-fA-F]{6})", value)
    if not m:
        raise ValueError("not a plain colour: " + value)
    h = m.group(1)
    return [int(h[i:i + 2], 16) for i in (0, 2, 4)]


def rgba(value):
    m = re.fullmatch(r"rgba\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*,\s*([0-9.]+)\s*\)", value.strip())
    return [int(m.group(i)) for i in (1, 2, 3)], float(m.group(4))


def lum(c):
    c = [v / 255 for v in c]
    c = [v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4 for v in c]
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def cr(a, b):
    x, y = sorted((lum(a), lum(b)), reverse=True)
    return (x + 0.05) / (y + 0.05)


def over(base, top, alpha):
    return [round(base[i] * (1 - alpha) + top[i] * alpha) for i in range(3)]


FAILS = []


def need(value, least, what):
    if value + 1e-9 < least:
        FAILS.append(f"{what}: {value:.2f} is under {least}")


def report(name, t):
    c = lambda k: rgb(t[k], t)
    hexa = lambda k: t[k].upper() if t[k].startswith("#") else t[k]

    print(f"\n## {name}\n")
    print("Text on the resting surfaces (4.5 or more):\n")
    print("| | " + " | ".join(f"{s} {hexa(s)}" for s in SURFACES) + " |")
    print("|---|" + "---|" * len(SURFACES))
    low = 99
    for k in ("text", "dim", "faint", "ai"):
        row = [cr(c(k), c(s)) for s in SURFACES]
        print(f"| {k} {hexa(k)} | " + " | ".join(f"{v:.2f}" for v in row) + " |")
        for s, v in zip(SURFACES, row):
            need(v, TEXT, f"{name}: {k} on {s}")
        low = min(low, min(row))
    print(f"\nLowest: {low:.2f}")

    print("\nText on the tint of each kind of clip (4.5 or more), and the edge of the kind as a mark on its tint and on a track (3.0 or more):\n")
    print("| Kind | tint | text | dim | faint | edge on tint | edge on lane |")
    print("|---|---|---|---|---|---|---|")
    for k in KINDS:
        bg = c(f"k-{k}-bg")
        vals = [cr(c(x), bg) for x in ("text", "dim", "faint")]
        e1, e2 = cr(c(f"k-{k}"), bg), cr(c(f"k-{k}"), c("lane"))
        print(f"| {k} | {hexa('k-' + k + '-bg')} | " + " | ".join(f"{v:.2f}" for v in vals) + f" | {e1:.2f} | {e2:.2f} |")
        for x, v in zip(("text", "dim", "faint"), vals):
            need(v, TEXT, f"{name}: {x} on the {k} tint")
        need(e1, MARK, f"{name}: edge of {k} on its tint")
        need(e2, MARK, f"{name}: edge of {k} on lane")

    print("\nFull colour for clips, the setting (4.5 or more):\n")
    row = [cr(c("onfull"), c(f"k-{k}-full")) for k in KINDS]
    print("| | " + " | ".join(KINDS) + " |")
    print("|---|" + "---|" * len(KINDS))
    print("| onfull on the full colour | " + " | ".join(f"{v:.2f}" for v in row) + " |")
    for k, v in zip(KINDS, row):
        need(v, TEXT, f"{name}: onfull on the full {k} colour")

    print("\nUnder the pointer (the surface becomes hover; faint is drawn as dim there):\n")
    for k in ("text", "dim", "ai"):
        v = cr(c(k), c("hover"))
        print(f"- {k} on hover {hexa('hover')}: {v:.2f}")
        need(v, TEXT, f"{name}: {k} on hover")
    print(f"- faint on hover: {cr(c('faint'), c('hover')):.2f}, not allowed, which is why it is drawn as dim")

    print("\nFixed pairs (4.5 or more):\n")
    pairs = [("onsolid", "solid", "text on the main button and on the person's half of the switch"),
             ("onsolid2", "solid", "key hint on the main button"),
             ("onai", "aibg", "text on the AI colour"),
             ("onai2", "aibg", "key hint on the AI colour"),
             ("stage", "hand", "the person's half of a note"),
             ("text", "drop", "text on a place to drop footage"),
             ("dim", "drop", "second line on a place to drop footage")]
    for a, b, what in pairs:
        v = cr(c(a), c(b))
        print(f"- {a} {hexa(a)} on {b} {hexa(b)}: {v:.2f} ({what})")
        need(v, TEXT, f"{name}: {a} on {b}")
    (sr, sa) = rgba(t["scrim"])
    for label, under in (("a white frame", [255, 255, 255]), ("a black frame", [0, 0, 0])):
        v = cr(c("onscrim"), over(under, sr, sa))
        print(f"- onscrim on scrim over {label}: {v:.2f}")
        need(v, TEXT, f"{name}: onscrim over {label}")

    print("\nMarks that are not text (3.0 or more), lowest over stage, bg, lane and blk:\n")
    on = ("stage", "bg", "lane", "blk")
    marks = [("hand", "playhead, selection, focus"), ("peak", "sound over the target, danger; never text"), ("w1", "level bar")]
    if name == "Dark":
        marks += [("aibg", "the AI's line and marks"), ("aiweak", "the AI's line while it is paused")]
    else:
        marks += [("aiedge", "the edge that every AI line and mark has in light")]
    for k, what in marks:
        v = min(cr(c(k), c(s)) for s in on)
        print(f"- {k} {hexa(k)}: {v:.2f} ({what})")
        need(v, MARK, f"{name}: {k} as a mark")
    v = min(cr(c("peak"), c(s)) for s in ("pop", "raise"))
    print(f"- peak on pop and raise, the lower: {v:.2f}")
    need(v, MARK, f"{name}: peak on pop and raise")
    v = cr(c("aiedge"), c("aibg"))
    print(f"- aiedge {hexa('aiedge')} on aibg {hexa('aibg')}: {v:.2f} (the dark edge of the AI colour)")
    need(v, MARK, f"{name}: aiedge on aibg")
    if name == "Light":
        print(f"- aibg on bg: {cr(c('aibg'), c('bg')):.2f} and aiweak on bg: {cr(c('aiweak'), c('bg')):.2f}, which is why in light every AI line and mark, paused or not, is drawn with its edge")

    print("\nThe wave of a sound clip on the tint of its kind (content of the clip, no rule; under 3.0 is marked):\n")
    for wk, kind in (("w1", "voice"), ("w2", "music"), ("w3", "sound")):
        v = cr(c(wk), c(f"k-{kind}-bg"))
        print(f"- {kind}: {wk} {hexa(wk)} on {hexa('k-' + kind + '-bg')}: {v:.2f}" + (" LOW" if v < MARK else ""))

    print("\nThe AI colour next to the hues of the kinds (it must stay apart from all of them):\n")
    print("- " + ", ".join(f"{k} {cr(c('aibg'), c('k-' + k)):.2f}" for k in KINDS))

    print("\nSteps between surfaces, told apart by position and edge, not by contrast (no rule):\n")
    for a, b in (("bg", "stage"), ("lane", "bg"), ("blk", "lane"), ("raise", "stage"), ("raise", "bg"), ("hover", "raise"), ("line", "bg"), ("line2", "bg"), ("line2", "stage")):
        print(f"- {a} on {b}: {cr(c(a), c(b)):.2f}")
    print(f"- switched off, the whole control at {t['o-off']}: dim on stage becomes {cr(over(c('stage'), c('dim'), float(t['o-off'])), c('stage')):.2f}")


if __name__ == "__main__":
    dark, light = read_tokens(os.path.join(HERE, "tokens.css"))
    report("Dark", dark)
    report("Light", light)
    if FAILS:
        print("\nBROKEN RULES:")
        for f in FAILS:
            print("  " + f)
        sys.exit(1)
    print("\nAll rules hold.")
