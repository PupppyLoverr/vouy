#!/usr/bin/env python3
"""Writes the notices of the Rust crates in the program to app/assets/licenses/THIRD-PARTY.txt.

Usage: packaging/third_party.py [--check]
Run it when Cargo.lock changes. With --check it writes nothing and fails when the file is out of date.
"""
import json
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "app/assets/licenses/THIRD-PARTY.txt"
TARGETS = [
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "x86_64-pc-windows-gnu",
]
NOTICE = re.compile(r"(licen[cs]es?|unlicense|copying|copyright|notice|authors|ftl)([-_. ].*)?$", re.I)
NOT_BUILT = {"tests", "examples", "benches"}
COPYRIGHT = re.compile(r"^//[/!]*\s*(Copyright .*\d{4}.*?)\s*$", re.M)
RULE = "-" * 78

HEADER = """Third-party crates in vo.uy Design

The Linux, macOS and Windows programs contain code from these Rust crates.
The list holds the crates of all systems, so one program has only a part of
them. The license texts follow after the list. Where a crate offers a choice
of licenses, all texts that come with it are printed.

This file is made by packaging/third_party.py. Do not edit it.
"""


def fail(message):
    sys.exit(f"Error: {message}")


def cargo(*args):
    done = subprocess.run(["cargo", *args, "--locked"], cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8")
    if done.returncode:
        fail(f"cargo {args[0]} failed")
    return done.stdout


def crates():
    used = set()
    for target in TARGETS:
        for line in cargo("tree", "-p", "vouy-design", "-e", "normal", "--target", target, "--prefix", "none", "-f", "{p}").splitlines():
            name, version = line.split()[:2]
            used.add((name, version.removeprefix("v")))
    packages = json.loads(cargo("metadata", "--format-version", "1"))["packages"]
    found = [p for p in packages if p["source"] and (p["name"], p["version"]) in used]
    return sorted(found, key=lambda p: (p["name"], p["version"]))


def clean(text):
    lines = [line.rstrip() for line in text.replace("\f", "\n").lstrip("\ufeff").splitlines()]
    return "\n".join(lines).strip("\n")


def read(path):
    data = path.read_bytes()
    try:
        return clean(data.decode("utf-8"))
    except UnicodeDecodeError:
        return clean(data.decode("latin-1"))


def notices(crate):
    root = pathlib.Path(crate["manifest_path"]).parent
    found = {}
    for path in root.rglob("*"):
        parts = path.relative_to(root).parts
        named = NOTICE.match(path.name) or "LICENSES" in parts[:-1] or path.name == crate["license_file"]
        if named and path.is_file() and path.suffix != ".rs" and not NOT_BUILT.intersection(parts[:-1]):
            found["/".join(parts)] = read(path)
    return sorted(found.items())


def standard_text(crate):
    license = crate["license"] or ""
    names = re.split(r"\s+OR\s+|\s*/\s*", license)
    if "MIT" in names:
        text = read(ROOT / "app/assets/licenses/hugeicons-MIT.txt")
        return "MIT", re.sub(r"\nCopyright .*\n", "", text)
    if "Apache-2.0" in names:
        return "Apache-2.0", read(ROOT / "vendor/desigma/LICENSE-APACHE")
    fail(f"{crate['name']} {crate['version']} has no license file, and there is no standard text for '{license}'")


def copyrights(crate):
    root = pathlib.Path(crate["manifest_path"]).parent
    return sorted({line for path in root.glob("src/**/*.rs") for line in COPYRIGHT.findall(path.read_text("utf-8", "replace"))})


def build():
    entries, texts = [], {}
    for crate in crates():
        title = f"{crate['name']} {crate['version']}"
        page = f"https://crates.io/crates/{crate['name']}/{crate['version']}"
        entry = [title, f"  License: {crate['license'] or crate['license_file']}", f"  Source: {crate['repository'] or page}"]
        if "MPL-2.0" in (crate["license"] or ""):
            entry.append(f"  The source code of this version, under the MPL-2.0, is at {page}")
        files = notices(crate)
        if not files:
            name, text = standard_text(crate)
            files = [(f"standard {name} text", text)]
            authors = crate["authors"] + copyrights(crate)
            entry.append("  The crate has no license file. " + ("It names these authors:" if authors else "It names no authors."))
            entry += [f"    {line}" for line in authors]
        for file, text in files:
            texts.setdefault(" ".join(text.split()), (text, []))[1].append(f"{title} ({file})")
        entries.append("\n".join(entry))
    parts = [HEADER, "\n\n".join(entries) + "\n"]
    for text, users in texts.values():
        parts.append("\n".join([RULE, "Used by:", *(f"  {user}" for user in users), RULE, "", text, ""]))
    return "\n".join(parts), len(entries)


def main():
    if sys.argv[1:] not in ([], ["--check"]):
        fail("Usage: packaging/third_party.py [--check]")
    text, count = build()
    name = OUT.relative_to(ROOT).as_posix()
    if sys.argv[1:]:
        if not OUT.is_file() or OUT.read_bytes() != text.encode("utf-8"):
            fail(f"{name} is out of date. Run packaging/third_party.py")
        print(f"{name} is up to date")
        return
    OUT.write_bytes(text.encode("utf-8"))
    print(f"{name}: {count} crates")


if __name__ == "__main__":
    main()
