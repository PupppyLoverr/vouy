#!/usr/bin/env python3
"""Writes docs/shortcuts.md: every command that has a key in at least one key set, the commands of the regions too.

It reads what the program reads: the commands of `crates/vv-desk-base/src/commands.rs` with its tables of names,
headings and merged ids, the commands the regions register in `crates/vv-desk-*/src`, and the four key sets in
`crates/vv-desk-base/assets/shortcuts`. The sets are merged as `keymap::merged` does. A test of the program
(`crates/vv-desktop/tests/keys.rs`) fails when the page and the program differ.

`--check` writes nothing and fails when the page on disk is not what would be written.
"""
import json
import re
import sys
from pathlib import Path

root = Path(__file__).resolve().parent.parent
base = root / "crates/vv-desk-base"
# The file name of each set and its name, in the order of the columns.
SETS = [("vouy", "V-O-U-Y"), ("finalcut", "Final Cut Pro"), ("premiere", "Premiere Pro"), ("resolve", "DaVinci Resolve")]
# The headings in the order of the page. A heading that is not here follows them.
ORDER = ["File", "Edit", "Clip", "Mark", "Playback", "Tools", "Timeline", "View", "AI", "Effects and settings", "Colour", "Sound", "Movement",
         "Words and captions", "Cameras", "Export", "Library", "Help"]
KEYS = {"space": "Space", "enter": "Enter", "escape": "Esc", "backspace": "Backspace", "delete": "Del", "home": "Home", "end": "End", "left": "Left",
        "right": "Right", "up": "Up", "down": "Down", "pageup": "Page Up", "pagedown": "Page Down", "tab": "Tab", "insert": "Ins"}
HELD = {"mod": "Ctrl", "ctrl": "Ctrl", "alt": "Alt", "shift": "Shift"}


def code(path):
    """The text of a source file without its tests."""
    text = path.read_text()
    cut = re.search(r"#\[cfg\(test\)\]\n(pub\(crate\) )?mod tests", text)
    return text[: cut.start()] if cut else text


def table(text, name, width):
    """The rows of a constant table of strings, such as WORDS."""
    body = re.search(r"pub const %s: [^=]+= &\[(.*?)\];" % name, text, re.S)
    row = r"\(" + r",\s*".join(['"([^"]*)"'] * width) + r"\)"
    return re.findall(row, body.group(1)) if body else []


def built_in(text):
    """The commands of commands.rs in their order: id, name, heading."""
    out = []
    call = re.compile(r'\b(command|on|opens!|lists!)\(\s*(?:"[a-z]+",\s*)?(concat!\("[^"]*", \$n\)|"[a-z_0-9.]+"),\s*(concat!\("[^"]*", \$n\)|"[^"]+")(?:,\s*"([^"]*)")?')
    digits = re.search(r"cameras!\(([0-9 ]+)\)", text)
    for kind, ident, name, heading in call.findall(text[text.index("macro_rules! cameras"):]):
        heading = {"opens!": "Tools", "lists!": "View"}.get(kind, heading)
        if "$n" in ident:
            for n in digits.group(1).split():
                glue = lambda part: re.match(r'concat!\("([^"]*)"', part).group(1) + n
                out.append((glue(ident), glue(name), heading))
        else:
            out.append((ident.strip('"'), name.strip('"'), heading))
    # The two commands of a camera stand side by side in the macro and one after the other in the list.
    cameras = [c for c in out if c[2] == "Cameras"]
    rest = [c for c in out if c[2] != "Cameras"]
    return rest + sorted(cameras, key=lambda c: "change" in c[0])


def regions():
    """The commands the regions register: id, name, heading."""
    call = re.compile(r'\bcommand\(\s*("[a-z_0-9.]+"|[A-Z_]+),\s*"([^"]+)",\s*("[^"]*"|[A-Za-z_]+)', re.S)
    loop = re.compile(r'\(\s*"([a-z_0-9.]+)",\s*"([^"]+)",\s*(?:\(\s*)?\|')
    out = []
    for path in sorted(root.glob("crates/vv-desk-*/src/**/*.rs")):
        if path == base / "src/commands.rs":
            continue
        text = code(path)
        names = dict(re.findall(r"(?:const|let)\s+([A-Za-z_]+)(?::\s*&(?:'static\s+)?str)?\s*=\s*\"([^\"]*)\"", text))
        word = lambda w: w.strip('"') if w.startswith('"') else names.get(w)
        for ident, name, heading in call.findall(text):
            if word(ident) and word(heading) is not None:
                out.append((word(ident), name, word(heading)))
        # Commands that are made in a loop over a list of ids and names, with one heading.
        for ident, name in loop.findall(text):
            heading = re.search(r'command\(id, name, "([^"]+)"', text)
            if heading:
                out.append((ident, name, heading.group(1)))
    return out


def listed():
    """Every command as `commands::listed` gives it."""
    text = (base / "src/commands.rs").read_text()
    words = {w[0]: w[1:] for w in table(text, "WORDS", 3)}
    headings = dict(table(text, "HEADINGS", 2))
    merged = dict(table(text, "ALIASES", 2))
    own = built_in(code(base / "src/commands.rs"))
    fixed = {c[0] for c in own}
    out, at = [], {}
    for ident, name, heading in own + regions():
        if ident in merged or (ident in at and ident in fixed):
            continue
        if ident in words:
            name, heading = words[ident][0], words[ident][1] or heading
        heading = headings.get(heading, heading)
        if ident in at:
            out[at[ident]] = (ident, name, heading)
        else:
            at[ident] = len(out)
            out.append((ident, name, heading))
    return out


def parse(key):
    """A written key such as `mod-shift-k` as the set of what is held and the key itself."""
    key = key.strip().lower()
    held, rest = set(), key
    while m := re.match(r"(mod|ctrl|alt|shift)-(?=.)", rest):
        held.add("mod" if m.group(1) == "ctrl" else m.group(1))
        rest = rest[m.end():]
    return (frozenset(held), rest)


def words(key):
    """`mod-shift-k` as "Ctrl Shift K"."""
    held, rest = parse(key)
    return " ".join([HELD[h] for h in ("mod", "alt", "shift") if h in held] + [KEYS.get(rest, rest.upper())])


def keys_of(name):
    return json.loads((base / f"assets/shortcuts/{name}.json").read_text())["keys"]


def merged(name):
    """The V-O-U-Y set with what the other set names on top. A key the set gives a command leaves every other one."""
    keys = {k: list(v) for k, v in keys_of("vouy").items()}
    if name != "vouy":
        theirs = keys_of(name)
        taken = {parse(k) for v in theirs.values() for k in v}
        for ident, own in keys.items():
            if ident not in theirs:
                own[:] = [k for k in own if parse(k) not in taken]
        keys.update(theirs)
    return keys


def lines():
    """One line for each command with a key: heading, name, and the keys in the four sets as they are written."""
    commands = listed()
    known = {c[0] for c in commands}
    sets = [merged(name) for name, _ in SETS]
    for (name, _), keys in zip(SETS, sets):
        unknown = sorted(set(keys) - known)
        if unknown:
            sys.exit(f"{name}.json names commands that are not found in the source: {', '.join(unknown)}")
        seen = {}
        for ident, own in keys.items():
            for k in own:
                if parse(k) in seen:
                    sys.exit(f"{name}: '{k}' is on both {seen[parse(k)]} and {ident}")
                seen[parse(k)] = ident
    out = []
    for ident, name, heading in commands:
        cells = [", ".join(words(k) for k in keys.get(ident, [])) for keys in sets]
        if any(cells):
            out.append((heading, name, cells[0], [c if c != cells[0] else "" for c in cells[1:]]))
    counts = [sum(1 for v in keys.values() if v) for keys in sets]
    return out, counts


def gathered(rows):
    """Nine lines that differ only in a digit from 1 to 9 become one: "Cut to camera 1 to 9", "1 to 9"."""
    out, i = [], 0
    span = lambda text: re.sub(r"(.*?)1$", r"\g<1>1 to \g<1>9", text) if " " in text else "1 to 9"
    while i < len(rows):
        run = rows[i:i + 9]
        heading, name, own, rest = rows[i]
        same = len(run) == 9 and name.endswith(" 1") and all(
            r == (heading, name[:-1] + str(n), own[:-1] + str(n), [c[:-1] + str(n) if c else "" for c in rest]) for n, r in enumerate(run, 1))
        if same and own.endswith("1") and "," not in own:
            out.append((heading, name[:-1] + "1 to 9", span(own), [span(c) if c else "" for c in rest]))
            i += 9
        else:
            out.append(rows[i])
            i += 1
    return out


def page():
    rows, counts = lines()
    rows = gathered(rows)
    headings = sorted({r[0] for r in rows}, key=lambda h: (ORDER.index(h) if h in ORDER else len(ORDER), h))
    cell = lambda text: text.replace("|", "\\|")
    text = [
        "# Keys",
        "",
        "Written by `scripts/shortcut-docs.py` from the commands and the key sets of the program. Do not change it by hand.",
        "",
        "Every command that has a key in at least one key set. A column for another set is empty where that set has the",
        "same key as V-O-U-Y, or none. Commands without a key are found by name in the field \"Do or find anything\" and in",
        "the menu. Every key can be changed in Settings, Keys. On a Mac, Ctrl is Cmd.",
        "",
        "A letter, a digit or a sign, alone or with Shift, acts only while no text field holds the caret.",
        "",
        "Commands with a key: " + ", ".join(f"{name} {n}" for (_, name), n in zip(SETS, counts)) + ".",
    ]
    for heading in headings:
        text += ["", f"**{heading}**", "", "| Command | Key | " + " | ".join(f"{name} set" for _, name in SETS[1:]) + " |", "|---|---|---|---|---|"]
        text += ["| " + " | ".join(cell(x) for x in [name, own, *rest]) + " |" for h, name, own, rest in rows if h == heading]
    return "\n".join(text) + "\n", len(rows), counts


if __name__ == "__main__":
    text, rows, counts = page()
    path = root / "docs/shortcuts.md"
    if "--check" in sys.argv:
        if path.read_text() != text:
            sys.exit("docs/shortcuts.md is not what scripts/shortcut-docs.py writes. Run the script.")
    else:
        path.write_text(text)
    print(rows, "lines;", ", ".join(f"{name} {n}" for (_, name), n in zip(SETS, counts)))
