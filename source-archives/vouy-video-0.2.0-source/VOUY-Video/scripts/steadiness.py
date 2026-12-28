#!/usr/bin/env python3
"""Works on a long film for as long as it is told and watches whether anything grows: memory, open files, threads and the
time that the same reading takes. The film itself is never saved. Works on Linux.

    scripts/steadiness.py vouy-video-mcp film.vvproj --minutes 60 [--folder footage]... [--work folder] [--seed 1]

It writes one line for each look into <work>/steadiness.jsonl and says at the end what grew and which calls were
refused. It ends with 1 when something grew beyond the limits below, or when the program ended or did not answer.
"""
import argparse
import json
import os
import random
import statistics
import subprocess
import sys
import tempfile
import threading
import time

# How much more the last third of the run may have than the second one.
MEMORY_MB = 200
MEMORY_PART = 0.12
FILES = 8
THREADS = 12
SLOWER = 1.6


class Program:
    def __init__(self, path, home, folders):
        env = dict(os.environ, VOUY_VIDEO_HOME=home, VOUY_VIDEO_NO_SOUND="1")
        os.makedirs(home, exist_ok=True)
        args = [path, "--headless", "--allow", "files,overwrite,outside"]
        for f in folders:
            args += ["--folder", f]
        self.log = open(os.path.join(home, "stderr.log"), "w")
        self.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.log, env=env, text=True)
        self.answers, self.came, self.n = {}, threading.Condition(), 0
        threading.Thread(target=self.read, daemon=True).start()
        self.ask("initialize", {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "steadiness", "version": "1"}})
        self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def read(self):
        for line in self.p.stdout:
            m = json.loads(line)
            if "id" in m and "method" not in m:
                with self.came:
                    self.answers[m["id"]] = m
                    self.came.notify_all()
        with self.came:
            self.came.notify_all()

    def send(self, m):
        self.p.stdin.write(json.dumps(m) + "\n")
        self.p.stdin.flush()

    def ask(self, method, params, limit=900):
        self.n += 1
        me = self.n
        self.send({"jsonrpc": "2.0", "id": me, "method": method, "params": params})
        until = time.time() + limit
        with self.came:
            while me not in self.answers:
                if self.p.poll() is not None:
                    raise SystemExit(f"The program ended with {self.p.returncode}.")
                if time.time() > until:
                    raise TimeoutError(f"{method} gave no answer in {limit} s")
                self.came.wait(1)
            m = self.answers.pop(me)
        if "error" in m:
            raise RuntimeError(m["error"])
        return m["result"]

    def call(self, tool, **arguments):
        r = self.ask("tools/call", {"name": tool, "arguments": arguments})
        if r.get("isError"):
            raise RuntimeError(f"{tool}: {r['content'][0]['text'][:300]}")
        if r.get("structuredContent"):
            return r["structuredContent"]
        for c in r["content"]:
            if c["type"] == "text":
                try:
                    return json.loads(c["text"])
                except ValueError:
                    pass
        return {}

    def state(self):
        d = f"/proc/{self.p.pid}"
        status = {l.split(":")[0]: l.split()[1] for l in open(d + "/status") if l.startswith(("VmRSS", "RssAnon", "VmHWM", "Threads"))}
        files = {}
        for f in os.listdir(d + "/fd"):
            try:
                name = os.readlink(f"{d}/fd/{f}")
            except OSError:
                continue
            files[name] = files.get(name, 0) + 1
        return {
            "memory": int(status["VmRSS"]) // 1024,
            "own": int(status["RssAnon"]) // 1024,
            "most": int(status["VmHWM"]) // 1024,
            "threads": int(status["Threads"]),
            "files": sum(files.values()),
        }


def main():
    a = argparse.ArgumentParser()
    a.add_argument("program")
    a.add_argument("film")
    a.add_argument("--minutes", type=float, default=20)
    a.add_argument("--folder", action="append", default=[])
    a.add_argument("--work")
    a.add_argument("--seed", type=int, default=1)
    a.add_argument("--every", type=float, default=20, help="seconds between looks")
    o = a.parse_args()
    work = os.path.abspath(o.work or tempfile.mkdtemp())
    os.makedirs(work, exist_ok=True)
    film = os.path.abspath(o.film)
    p = Program(os.path.abspath(o.program), os.path.join(work, "home"), [work, os.path.dirname(film), *map(os.path.abspath, o.folder)])
    r = random.Random(o.seed)
    p.call("project_open", path=film, discard=True)
    outline = p.call("timeline_get", detail="outline", max_chars=200000)
    long = p.call("project_state")
    seconds = next((s["seconds"] for s in long.get("sequences", []) if s.get("active")), None) or outline.get("seconds") or 600.0
    first = p.call("history")
    done, refused, spent = {}, [], {}

    def at(room=60.0):
        return round(r.uniform(5, max(6.0, seconds - room)), 3)

    def near(t, span=20.0):
        """Clips of a part of the film, each with the kind of its track."""
        got = p.call("timeline_get", **{"from": t, "to": t + span})
        return [dict(c, kind=k["kind"]) for k in got["tracks"] if k["kind"] != "caption" for c in k.get("clips", [])]

    def edit():
        clips = near(at())
        if not clips:
            return
        c = r.choice(clips)
        what = r.choice(["name", "split", "title", "move", "effect" if c["kind"] == "video" else "volume"])
        if what == "name":
            p.call("clip_update", clips=[c["id"]], note=f"looked at {r.random():.3f}")
        elif what == "volume":
            p.call("sound_level", clips=[c["id"]], volume=round(r.uniform(-12, 0), 1))
        elif what == "effect":
            p.call("effect_add", clips=[c["id"]], kind="lens_blur")
        elif what == "split":
            p.call("clip_split", times=[round(float(c["start"]) + 0.5, 3)], clips=[c["id"]])
        elif what == "title":
            p.call("title_add", id="title/lower-third-clean", start=at(), seconds=3)
        else:
            p.call("clip_trim", clip=c["id"], edge="end", to=round(float(c.get("end", c["start"] + c.get("seconds", 1))) - 0.2, 3))

    def back():
        n = r.randint(1, 4)
        try:
            for _ in range(n):
                p.call("undo")
            if r.random() < 0.5:
                p.call("redo")
        except RuntimeError as e:
            if "nothing to undo" not in str(e):
                raise

    def play():
        p.call("show_user", time=at(), play=True)
        time.sleep(r.uniform(2, 6))
        p.call("show_user", play=False)

    def scrub():
        t = at(90)
        for i in range(25):
            p.call("show_user", time=round(t + i * r.uniform(0.2, 2.5), 3))
            time.sleep(0.04)

    def search():
        p.call("media_search", query=r.choice(["a person walks", "water", "city at night", "hands", "a road"]))
        p.call("words_get", **{"from": at(), "to": seconds})

    def export():
        t = at()
        p.call("export", path=os.path.join(work, "part.mp4"), overwrite=True, width=640, height=360, **{"from": t, "to": round(t + 2, 3)})

    def look():
        t = at()
        p.call("view_strip", **{"from": t, "to": t + 30})
        p.call("view_frame", time=t)

    def hear():
        t = at(90)
        p.call("sound_measure", **{"from": t, "to": t + 60})

    jobs = [(edit, 8), (back, 3), (play, 3), (scrub, 3), (search, 2), (export, 1), (look, 3), (hear, 1)]
    bag = [f for f, n in jobs for _ in range(n)]
    out = open(os.path.join(work, "steadiness.jsonl"), "w")
    began, rows = time.time(), []

    def reading():
        """The same reading each time: a part of the timeline, the state of the project and one picture."""
        took = []
        for _ in range(3):
            t = time.time()
            p.call("timeline_get", **{"from": seconds / 2, "to": seconds / 2 + 60})
            p.call("project_state")
            took.append(time.time() - t)
        return round(statistics.median(took) * 1000, 1)

    def watch():
        s = {"minute": round((time.time() - began) / 60, 2), **p.state(), "reading_ms": reading(), "load": round(os.getloadavg()[0], 1), "calls": sum(done.values())}
        rows.append(s)
        out.write(json.dumps(s) + "\n")
        out.flush()
        print(json.dumps(s), flush=True)

    watch()
    last = time.time()
    while time.time() - began < o.minutes * 60:
        f = r.choice(bag)
        t = time.time()
        try:
            f()
            done[f.__name__] = done.get(f.__name__, 0) + 1
        except RuntimeError as e:
            refused.append(f"{f.__name__}: {e}")
        spent[f.__name__] = spent.get(f.__name__, 0) + time.time() - t
        if time.time() - last > o.every:
            last = time.time()
            watch()
    # Everything that was made is taken back, so the film ends as it began.
    n = 0
    while n < 5000:
        try:
            if p.call("undo").get("undone") is False:
                break
        except RuntimeError:
            break
        n += 1
    time.sleep(5)
    watch()
    third = len(rows) // 3
    middle, end = rows[third:2 * third] or rows, rows[2 * third:] or rows
    grown = []

    def compare(key, name, limit):
        a, b = statistics.median(x[key] for x in middle), statistics.median(x[key] for x in end)
        print(f"{name}: {a:.0f} in the second third, {b:.0f} in the last, {rows[-1][key]:.0f} at rest")
        if b > limit(a):
            grown.append(f"{name} grew from {a:.0f} to {b:.0f}")

    compare("own", "Memory in MB", lambda a: a + max(MEMORY_MB, a * MEMORY_PART))
    compare("files", "Open files", lambda a: a + FILES)
    compare("threads", "Threads", lambda a: a + THREADS)
    compare("reading_ms", "The same reading in ms", lambda a: a * SLOWER + 5)
    for k in sorted(done):
        print(f"{k}: {done[k]} times, {spent[k] / done[k]:.2f} s each")
    kinds = {}
    for e in refused:
        kinds[e[:120]] = kinds.get(e[:120], 0) + 1
    for k, n in sorted(kinds.items(), key=lambda x: -x[1])[:12]:
        print(f"refused {n} times: {k}")
    print("Steady." if not grown else "Not steady: " + "; ".join(grown) + ".")
    p.p.stdin.close()
    try:
        p.p.wait(30)
    except subprocess.TimeoutExpired:
        p.p.kill()
        grown.append("the program did not end by itself")
    sys.exit(1 if grown else 0)


if __name__ == "__main__":
    main()
