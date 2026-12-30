#!/usr/bin/env python3
"""Tries the Windows packages in dist/ under Wine: installer, command line, exports, MCP, uninstaller.

Usage: packaging/windows/test_with_wine.py [LINUX_PROGRAM]
Needs wine, Pillow and the mingw compiler. With a Linux build of the same source, the exports of both are compared,
which also needs pdftoppm. Wine is not Windows: this finds packaging mistakes, not all problems.
"""
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import time

from PIL import Image, ImageChops

ROOT = pathlib.Path(__file__).resolve().parents[2]
VERSION = re.search(r'^version = "(.+)"', (ROOT / "app/Cargo.toml").read_text(), re.M)[1]
SETUP = ROOT / f"dist/vouy-design-{VERSION}-windows-x86_64-setup.exe"
LINUX = sys.argv[1] if len(sys.argv) > 1 else None
KEY = r"HKCU\Software\Microsoft\Windows\CurrentVersion"
CLASSES = r"HKCU\Software\Classes"

work = pathlib.Path(tempfile.mkdtemp(prefix="vouy-wine-"))
env = dict(os.environ, WINEPREFIX=str(work / "wine"), WINEDEBUG="-all", WINEDLLOVERRIDES="mscoree,mshtml,winemenubuilder.exe=")
for name in ("DISPLAY", "WAYLAND_DISPLAY"):
    env.pop(name, None)


def ok(condition, what, detail=""):
    print(("ok    " if condition else "FAIL  ") + what)
    if not condition:
        sys.exit(f"      {detail}")


def wine(*args, **more):
    return subprocess.run(["wine", *map(str, args)], env=env, capture_output=True, timeout=120, **more)


def registry(key, value=None):
    done = wine("reg", "query", key, *(["/ve"] if value == "" else ["/v", value] if value else []))
    found = re.search(r"REG_\w+ {4}(.*?)\r?$", done.stdout.decode("utf-8", "replace"), re.M)
    return found[1] if done.returncode == 0 and found else ("" if done.returncode == 0 else None)


def windows_path(path):
    return "Z:" + str(path).replace("/", "\\")


def talk(command, requests, **more):
    lines = [{"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}}]
    lines.append({"jsonrpc": "2.0", "method": "notifications/initialized"})
    lines += [{"jsonrpc": "2.0", "id": i + 1, "method": m, "params": p} for i, (m, p) in enumerate(requests)]
    done = subprocess.run(command, input="".join(json.dumps(line) + "\n" for line in lines).encode(), capture_output=True, timeout=120, **more)
    answers = {a["id"]: a for a in map(json.loads, done.stdout.splitlines())}
    ok(len(answers) == len(requests) + 1, f"MCP answers {len(requests) + 1} requests", done.stderr or done.stdout)
    for answer in answers.values():
        ok("error" not in answer and not answer["result"].get("isError"), f"MCP answer {answer['id']}", json.dumps(answer)[:600])
    return answers


def tool(name, /, **arguments):
    return "tools/call", {"name": name, "arguments": arguments}


def install():
    done = wine(SETUP, "/S")
    ok(done.returncode == 0, "silent install", done)


def add_icu():
    """Windows has icuuc.dll since version 1703, and Wine 9 has not. gpui calls one function of it."""
    system = work / "wine/drive_c/windows/system32"
    if not (system / "icuuc.dll").exists():
        code = "__declspec(dllexport) int u_strlen(const unsigned short *s) { int n = 0; while (s[n]) n++; return n; }"
        subprocess.run(["x86_64-w64-mingw32-gcc", "-shared", "-x", "c", "-", "-o", str(system / "icuuc.dll")], input=code.encode(), check=True)
        print("note  this Wine has no icuuc.dll, a stand-in with u_strlen is used")


def test():
    ok(wine("wineboot", "-i").returncode == 0, "new wine folder")
    add_icu()
    user = next(p for p in (work / "wine/drive_c/users").iterdir() if p.name != "Public")
    place = user / "AppData/Local/Programs/vouy-design"
    program = place / "vouy-design.exe"
    install()
    names = {p.relative_to(place).as_posix() for p in place.rglob("*")}
    ok({"vouy-design.exe", "uninstall.exe", "licenses/LICENSE", "licenses/THIRD-PARTY.txt", "licenses/mingw-w64.txt"} <= names, "program files", names)
    ok((user / "AppData/Roaming/Microsoft/Windows/Start Menu/Programs/vo.uy Design.lnk").is_file(), "start menu entry")
    ok(registry(KEY + r"\Uninstall\uy.vo.design", "DisplayVersion") == VERSION, "entry in Apps and features")
    where = registry(KEY + r"\App Paths\vouy-design.exe", "")
    ok(where and where.endswith(r"\AppData\Local\Programs\vouy-design\vouy-design.exe"), "App Paths", where)
    kind = registry(CLASSES + r"\.vouydesign", "")
    command = registry(CLASSES + "\\" + (kind or "none") + r"\shell\open\command", "")
    ok(command == f'"{where}" "%1"', ".vouydesign opens the program", command)

    done = wine(program, "--version")
    ok(done.stdout.decode().strip() == f"vouy-design {VERSION}" and done.returncode == 0, "--version", done)
    shake = json.loads(wine(program, "handshake").stdout)
    ok(shake["exec"].lower() == where.lower() and shake["app"] == "uy.vo.design", "handshake names the installed program", shake)
    ok(wine(program, "check", "gone.vouydesign").returncode == 1, "a missing file is an error")

    designs = user / "Documents/Entw\u00fcrfe \u65e5\u672c"
    designs.mkdir(parents=True)
    design = designs / "Poster \u00e9.vouydesign"
    shadow = {"x": 0, "y": 8, "blur": 24, "color": "#00000055"}
    fade = {"type": "linear", "angle": 45, "stops": [{"at": 0, "color": "#1E90FF"}, {"at": 1, "color": "#FF4FA0"}]}
    answers = talk(
        ["wine", str(program), "mcp", "--root", windows_path(designs)],
        [
            ("tools/list", {}),
            tool("design_create", file=design.name),
            tool("design_add", file=design.name, kind="frame", name="Card", x=20, y=20, w=360, h=240, fill="#FFFFFF", corner_radius=24, shadow=shadow),
            tool("design_add", file=design.name, kind="ellipse", x=60, y=60, w=120, h=120, fill=fade, stroke="#102040", stroke_width=3),
            tool("design_add", file=design.name, kind="star", x=220, y=60, w=100, h=100, fill="#FFC020", rotation=12, blur=2),
            tool("design_add", file=design.name, kind="text", x=60, y=200, text="Hello from Windows \u00e9\u00df", font_size=24, fill="#111111"),
            tool("design_read", file=design.name),
        ],
        env=env,
    )
    ok(len(answers[1]["result"]["tools"]) >= 12, "MCP lists the tools")
    ok(design.is_file(), "MCP wrote the design, with a name outside ASCII")
    done = wine(program, "check", windows_path(design))
    ok(done.returncode == 0 and b"layers: 4" in done.stdout, "check", done)

    for end in ("png", "svg", "pdf", "jpg"):
        ours, theirs = work / f"windows.{end}", work / f"linux.{end}"
        done = wine(program, "export", windows_path(design), "--to", windows_path(ours), "--scale", "2")
        ok(done.returncode == 0 and ours.stat().st_size > 500, f"export {end}", done)
        if not LINUX:
            continue
        subprocess.run([LINUX, "export", str(design), "--to", str(theirs), "--scale", "2"], check=True, capture_output=True)
        if ours.read_bytes() == theirs.read_bytes():
            ok(True, f"{end} is the same as on Linux, byte for byte")
        elif end == "svg":
            ok(False, "svg is the same as on Linux", f"{ours} {theirs}")
        else:
            compare(ours, theirs, end)
    if len(sys.argv) > 2:
        shutil.copytree(designs, sys.argv[2], dirs_exist_ok=True)
        for file in work.glob("*.*"):
            shutil.copy(file, sys.argv[2])

    (place / "licenses/mine.vouydesign").write_text("mine")
    program.write_bytes(b"old")
    wine("reg", "add", KEY + r"\Uninstall\uy.vo.design", "/v", "DisplayVersion", "/d", "0.0.1", "/f")
    install()
    ok(program.stat().st_size > 1_000_000 and registry(KEY + r"\Uninstall\uy.vo.design", "DisplayVersion") == VERSION, "a second install replaces the first")

    busy = subprocess.Popen(["wine", str(program), "mcp"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    busy.stdin.write(b'{"jsonrpc":"2.0","id":1,"method":"ping"}\n')
    busy.stdin.flush()
    busy.stdout.readline()
    ok(wine(SETUP, "/S").returncode == 3, "an install over a running program stops with code 3")
    busy.stdin.close()
    ok(busy.wait(30) == 0, "MCP ends when its input ends")

    wine(place / "uninstall.exe", "/S")
    # The uninstaller goes on from a copy of itself.
    for _ in range(40):
        if not program.exists() and registry(KEY + r"\Uninstall\uy.vo.design") is None:
            break
        time.sleep(0.5)
    time.sleep(1)
    left = [p.relative_to(place).as_posix() for p in place.rglob("*")] if place.exists() else []
    ok(left == ["licenses", "licenses/mine.vouydesign"], "uninstall removes the program and leaves a design in its folder", left)
    ok(design.is_file(), "the design in Documents is still there")
    ok(not (user / "AppData/Roaming/Microsoft/Windows/Start Menu/Programs/vo.uy Design.lnk").exists(), "no start menu entry left")
    for key in (KEY + r"\Uninstall\uy.vo.design", KEY + r"\App Paths\vouy-design.exe", CLASSES + r"\.vouydesign", CLASSES + r"\uy.vo.design.document"):
        ok(registry(key) is None, f"no registry entry {key}")


def compare(ours, theirs, end):
    images = []
    for file in (ours, theirs):
        if end == "pdf":
            subprocess.run(["pdftoppm", "-r", "144", "-png", "-singlefile", str(file), str(file.with_name(file.stem + "-pdf"))], check=True)
            file = file.with_name(file.stem + "-pdf.png")
        images.append(Image.open(file).convert("RGBA"))
    ok(images[0].size == images[1].size, f"{end} has the size of the Linux one", [i.size for i in images])
    most = max(high for _, high in ImageChops.difference(*images).getextrema())
    ok(most <= 1, f"{end} has the pixels of the Linux one, largest difference {most} of 255")


try:
    test()
    print("All passed. This was Wine, not Windows.")
finally:
    subprocess.run(["wineserver", "-k"], env=env, stderr=subprocess.DEVNULL)
    time.sleep(1)
    shutil.rmtree(work, ignore_errors=True)
