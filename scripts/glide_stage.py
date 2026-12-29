"""A window for the native Glide checks. It shows things and says what reached it.

The checks in app/src/glide_native.rs start it, write one command on each line
and read one JSON object from each line. Every time is taken here, with one
clock, so what is measured is what a person would see.
"""
import json
import queue
import random
import sys
import threading
import time
import tkinter as tk

RED, BLUE, GROUND = "#e61e28", "#1e5ae6", "#f4f4f4"

if sys.platform == "win32":
    import ctypes

    ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))


def say(**what):
    print(json.dumps(what), flush=True)


class Stage:
    def __init__(self):
        self.root = tk.Tk()
        self.root.title("Glide stage")
        self.root.attributes("-fullscreen", True)
        self.root.attributes("-topmost", True)
        self.canvas = tk.Canvas(self.root, bg=GROUND, highlightthickness=0)
        self.canvas.pack(fill="both", expand=True)
        self.dice = random.Random(7)
        self.commands = queue.Queue()
        self.targets = None
        self.down = set()
        self.path = []
        self.other = None
        self.canvas.bind("<ButtonPress-1>", self.press)
        self.canvas.bind("<ButtonRelease-1>", lambda e: say(up="mouse", x=e.x_root, y=e.y_root, points=len(self.path)))
        self.canvas.bind("<B1-Motion>", lambda e: self.path.append((e.x, e.y)))
        self.root.bind("<KeyPress>", self.key_down)
        self.root.bind("<KeyRelease>", self.key_up)
        threading.Thread(target=self.read, daemon=True).start()
        self.root.after(400, self.ready)
        self.root.after(5, self.obey)

    def ready(self):
        self.root.lift()
        self.root.focus_force()
        self.root.update()
        say(ready=True, w=self.root.winfo_width(), h=self.root.winfo_height())

    def read(self):
        for line in sys.stdin:
            self.commands.put(line.split())
        self.commands.put(["end"])

    def obey(self):
        while not self.commands.empty():
            name, *rest = self.commands.get()
            getattr(self, "do_" + name)(*rest)
        self.root.after(5, self.obey)

    def do_end(self):
        self.root.destroy()

    def do_clear(self):
        self.targets = None
        self.path = []
        self.canvas.delete("all")
        self.root.focus_force()
        self.root.update()
        say(clear=True)

    def do_swatch(self):
        w, h = self.root.winfo_width(), self.root.winfo_height()
        self.canvas.create_rectangle(0, 0, w, h, fill=RED, width=0)
        self.root.update()
        x, y = self.root.winfo_rootx() + w / 2, self.root.winfo_rooty() + h / 2
        say(swatch=True, x=x / self.root.winfo_screenwidth(), y=y / self.root.winfo_screenheight())

    def do_move(self, secs):
        box = self.canvas.create_rectangle(0, 300, 60, 360, fill=BLUE, width=0)
        self.root.update()
        start, drawn = time.perf_counter(), 0

        def step():
            nonlocal drawn
            t = time.perf_counter() - start
            if t > float(secs):
                self.canvas.delete(box)
                say(moved=drawn, secs=t)
                return
            x = int(t * 400) % 700
            self.canvas.coords(box, x, 300, x + 60, 360)
            self.root.update_idletasks()
            drawn += 1
            self.root.after(8, step)

        step()

    def do_words(self, y, *words):
        self.canvas.create_text(120, int(y), text=" ".join(words), anchor="nw", fill="black", font=("Arial", -28))
        self.root.update()
        say(words=True)

    def do_small(self, y, *words):
        self.canvas.create_text(120, int(y), text=" ".join(words), anchor="nw", fill="black", font=("Arial", -13))
        self.root.update()
        say(words=True)

    def do_cover(self):
        self.other = tk.Toplevel(self.root)
        self.other.title("Glide cover")
        self.other.geometry("300x200+40+40")
        self.other.attributes("-topmost", True)
        self.other.bind("<KeyPress>", self.key_down)
        self.other.bind("<KeyRelease>", self.key_up)
        self.other.update()
        self.other.focus_force()
        say(cover=True)

    def do_uncover(self):
        self.other.destroy()
        self.root.focus_force()
        self.root.update()
        say(uncover=True)

    def do_targets(self, count, speed="0", shown="1"):
        self.targets = {"left": int(count), "speed": float(speed), "shown": int(shown), "ms": [], "missed": 0, "extra": 0, "open": {}, "round": 0}
        self.next_target()

    def next_target(self):
        t = self.targets
        if t is None:
            return
        if t["left"] == 0:
            say(targets=True, ms=t["ms"], missed=t["missed"], extra=t["extra"])
            self.targets = None
            return
        t["left"] -= 1
        self.root.after(self.dice.randrange(100, 600), self.show_target)

    def show_target(self):
        t = self.targets
        if t is None:
            return
        t["round"] += 1
        w, h = self.root.winfo_width(), self.root.winfo_height()
        # Zero stands for one target that always comes back to the same place.
        slot = (w - 400) // max(1, t["shown"])
        for i in range(max(1, t["shown"])):
            x, y = 200 + slot * i + self.dice.randrange(max(1, slot - 120)), self.dice.randrange(160, h - 200)
            if not t["shown"]:
                x, y = w // 2, h // 2
            item = self.canvas.create_rectangle(x, y, x + 56, y + 56, fill=RED, width=0)
            t["open"][item] = None
        self.root.update()
        now = time.perf_counter()
        for item in t["open"]:
            t["open"][item] = now
        if t["speed"]:
            self.fly(t["round"], 1)
        self.root.after(2000, lambda r=t["round"]: self.give_up(r))

    def fly(self, round_, way):
        t = self.targets
        if t is None or t["round"] != round_ or not t["open"]:
            return
        for item in t["open"]:
            x = self.canvas.coords(item)[0]
            way = -1 if x > self.root.winfo_width() - 120 else 1 if x < 60 else way
            self.canvas.move(item, way * t["speed"] / 100, 0)
        self.root.after(10, lambda: self.fly(round_, way))

    def give_up(self, round_):
        t = self.targets
        if t is None or t["round"] != round_ or not t["open"]:
            return
        t["missed"] += len(t["open"])
        self.finish()

    def finish(self):
        for item in self.targets["open"]:
            self.canvas.delete(item)
        self.targets["open"] = {}
        self.root.update()
        self.next_target()

    def press(self, e):
        now = time.perf_counter()
        self.path = [(e.x, e.y)]
        t = self.targets
        if t is None:
            say(down="mouse", x=e.x_root, y=e.y_root)
            return
        for item, since in list(t["open"].items()):
            x0, y0, x1, y1 = self.canvas.coords(item)
            if x0 <= e.x <= x1 and y0 <= e.y <= y1:
                t["ms"].append((now - since) * 1000)
                del t["open"][item]
                self.canvas.delete(item)
                self.root.update()
                if not t["open"]:
                    self.finish()
                return
        t["extra"] += 1

    def key_down(self, e):
        if e.keysym not in self.down:
            self.down.add(e.keysym)
            say(down=e.keysym)

    def key_up(self, e):
        self.down.discard(e.keysym)
        say(up=e.keysym)


Stage().root.mainloop()
