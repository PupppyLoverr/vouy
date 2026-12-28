#!/usr/bin/env python3
"""Measures the real program and writes docs/benchmarks.md. Needs ffmpeg for the test clips.

    scripts/benchmark.py target/compact/vouy-video [folder for test files]
"""
import datetime
import json
import os
import platform
import subprocess
import sys
import tempfile
import time

PROGRAM = os.path.abspath(sys.argv[1])
WORK = os.path.abspath(sys.argv[2]) if len(sys.argv) > 2 else tempfile.mkdtemp()
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "docs", "benchmarks.md")
HOME = os.path.join(WORK, "home")
ENV = dict(os.environ, VOUY_VIDEO_HOME=HOME, VOUY_VIDEO_NO_SOUND="1")
os.makedirs(HOME, exist_ok=True)


def clip(name, size, rate, seconds, codec):
    path = os.path.join(WORK, name)
    if not os.path.exists(path):
        source = f"mandelbrot=s={size}:r={rate}:maxiter=300"
        sound = f"sine=f=330:r=48000:d={seconds}"
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", source, "-f", "lavfi", "-i", sound, "-t", str(seconds), *codec, "-c:a", "aac", path], check=True)
    return path


class Agent:
    """The program as an agent uses it: MCP over standard input and output."""

    def __init__(self):
        self.p = subprocess.Popen([PROGRAM, "mcp", "--headless", "--folder", WORK, "--allow", "files,overwrite"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=ENV, text=True)
        self.id = 0
        self.ask("initialize", {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "benchmark", "version": "1"}})
        self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def send(self, m):
        self.p.stdin.write(json.dumps(m) + "\n")
        self.p.stdin.flush()

    def ask(self, method, params):
        self.id += 1
        self.send({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params})
        for line in self.p.stdout:
            m = json.loads(line)
            if m.get("id") == self.id and "method" not in m:
                if "error" in m:
                    raise SystemExit(f"{method}: {m['error']}")
                return m["result"]
        raise SystemExit("The program ended.")

    def call(self, tool, **arguments):
        r = self.ask("tools/call", {"name": tool, "arguments": arguments})
        if r.get("isError"):
            raise SystemExit(f"{tool}: {r['content'][0]['text']}")
        return r.get("structuredContent") or {}

    def memory(self):
        for line in open(f"/proc/{self.p.pid}/status"):
            if line.startswith("VmHWM"):
                return int(line.split()[1]) / 1024

    def end(self):
        self.p.stdin.close()
        self.p.wait(30)


def timed(f, *a, **k):
    t = time.time()
    r = f(*a, **k)
    return time.time() - t, r


rows = []


def row(group, what, value):
    rows.append((group, what, value))
    print(f"{what}: {value}", flush=True)


H264 = ["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p"]
hd = clip("hd.mp4", "1920x1080", 30, 20, H264)
uhd = clip("uhd.mp4", "3840x2160", 30, 8, H264)

t = [timed(subprocess.run, [PROGRAM, "version"], env=ENV, capture_output=True)[0] for _ in range(5)]
row("Program", "Size of the program", f"{os.path.getsize(PROGRAM) / 1e6:.1f} MB")
row("Program", "Start of the command line", f"{sorted(t)[2] * 1000:.0f} ms")
t, a = timed(Agent)
row("Program", "Start of the MCP server until it answers", f"{t * 1000:.0f} ms")


most = 0


def speed(what, name, seconds, **more):
    """Exports with a program that was just started, so that no picture is ready from before."""
    global a, most
    path = os.path.join(WORK, name)
    project = os.path.join(WORK, name + ".vvproj")
    a.call("project_save", path=project)
    most = max(most, a.memory())
    a.end()
    a = Agent()
    a.call("project_open", path=project)
    t, _ = timed(a.call, "export", path=path, overwrite=True, **more)
    frames = int(subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v", "-count_packets", "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0", path], capture_output=True, text=True, check=True).stdout.strip().strip(","))
    row("Export to H.264", what, f"{frames / t:.0f} frames per second ({seconds / t:.1f} times real time)")


a.call("project_create", name="Import", discard=True)
t, r = timed(a.call, "media_import", paths=[hd, uhd])
row("Editing", "Import of two files", f"{t * 1000:.0f} ms")


def media(path):
    return a.call("media_import", paths=[path])["added"][0]["id"]


a.call("project_create", name="One clip", width=1920, height=1080, fps=30, discard=True)
m = media(hd)
first = a.call("clip_add", clips=[{"media": m, "start": 0, "in": 0, "out": 20}])["clips"][0]["id"]
times = [timed(a.call, "view_frame", time=s)[0] for s in (3.1, 11.7, 6.4, 17.2, 9.9)]
row("Editing", "One finished 1080p frame at a random place, as a picture for an agent", f"{sorted(times)[2] * 1000:.0f} ms")
speed("1080p, one clip", "one.mp4", 20)
a.call("look_apply", clips=[first], id="look/warm-film")
speed("1080p, one clip with a look", "look.mp4", 20)
a.call("track_edit", action="add", kind="video")
pictures = [t["id"] for t in a.call("timeline_get")["tracks"] if t["kind"] == "video"]
a.call("clip_add", clips=[{"media": m, "track": pictures[1], "start": 0, "in": 0, "out": 20, "transform": {"scale": 40, "position": [500, 250]}}, {"generator": "title", "track": pictures[2], "start": 0, "duration": 20, "params": {"text": "Benchmark"}}])
assert sum(len(t["clips"]) for t in a.call("timeline_get")["tracks"] if t["kind"] == "video") == 3
speed("1080p, look, picture in picture and a title", "three.mp4", 20)

a.call("project_create", name="4K", width=3840, height=2160, fps=30, discard=True)
m = media(uhd)
a.call("clip_add", clips=[{"media": m, "start": 0, "in": 0, "out": 8}])
speed("4K, one clip", "uhd-out.mp4", 8)

a.call("project_create", name="Large", discard=True)
t, _ = timed(a.call, "clip_add", clips=[{"generator": "solid", "start": i * 2, "duration": 2} for i in range(2000)])
row("Editing", "2,000 clips added in one call", f"{t:.1f} s")
t, _ = timed(a.call, "undo")
row("Editing", "Undo of that", f"{t * 1000:.0f} ms")
row("Memory", "Most memory used by one of the programs above", f"{max(most, a.memory()) / 1000:.1f} GB")
a.end()

cpu = next((l.split(":")[1].strip() for l in open("/proc/cpuinfo") if l.startswith("model name")), platform.processor())
lines = ["# Benchmarks", "", f"Measured with `scripts/benchmark.py` on {datetime.date.today():%d %B %Y}. The computer: {cpu}, {os.cpu_count()} cores, no graphics card, {platform.system()}.", "", "The picture is calculated on the processor, so more cores help. Decoding and encoding on a graphics card was not measured. The test clips are full of fine detail, which is hard work for the encoder. Each export runs in a program that was just started."]
last = None
groups = list(dict.fromkeys(r[0] for r in rows))
for g, what, value in sorted(rows, key=lambda r: groups.index(r[0])):
    if g != last:
        lines += ["", f"## {g}", "", "| What | Result |", "|---|---|"]
        last = g
    lines.append(f"| {what} | {value} |")
# What was measured in other ways stays.
MORE = "## Measured in other ways"
old = open(OUT).read() if os.path.exists(OUT) else ""
more = "\n" + old[old.index(MORE):] if MORE in old else ""
open(OUT, "w").write("\n".join(lines) + "\n" + more)
