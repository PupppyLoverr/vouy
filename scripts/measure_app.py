"""How long Vouy takes to open on Windows, and what it uses while nobody does.

    python scripts/measure_app.py vouy-app.exe OUT.json
"""
import ctypes
import json
import os
import sqlite3
import subprocess
import sys
import time
from ctypes import wintypes as w

user, kernel = ctypes.WinDLL("user32"), ctypes.WinDLL("kernel32")
kernel.OpenProcess.restype = w.HANDLE
ROUNDS, REST, WATCH = 31, 20, 30


class Memory(ctypes.Structure):
    _fields_ = [("size", w.DWORD), ("faults", w.DWORD)] + [(n, ctypes.c_size_t) for n in ("peak_set", "set", "a", "b", "c", "d", "private", "peak_private")]


def window(pid):
    found = []

    @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def each(hwnd, _):
        owner, box = w.DWORD(), w.RECT()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        user.GetWindowRect(hwnd, ctypes.byref(box))
        if owner.value == pid and user.IsWindowVisible(hwnd) and box.right - box.left > 300:
            found.append(hwnd)
        return not found

    user.EnumWindows(each, 0)
    return found[0] if found else None


def start(exe):
    begin = time.perf_counter()
    proc = subprocess.Popen([exe])
    while not window(proc.pid):
        if proc.poll() is not None or time.perf_counter() - begin > 60:
            raise SystemExit(f"No window came. The program ended with {proc.poll()}")
        time.sleep(0.002)
    # It answers messages now, so it is more than a frame.
    user.SendMessageTimeoutW(window(proc.pid), 0, 0, 0, 2, 20000, ctypes.byref(ctypes.c_size_t()))
    return proc, (time.perf_counter() - begin) * 1000


def end(proc):
    subprocess.run(["taskkill", "/T", "/F", "/PID", str(proc.pid)], capture_output=True)
    proc.wait(30)


def used(proc):
    handle = w.HANDLE(int(proc._handle))
    times = [w.FILETIME() for _ in range(4)]
    kernel.GetProcessTimes(handle, *map(ctypes.byref, times))
    cpu = sum((t.dwHighDateTime << 32 | t.dwLowDateTime) / 1e7 for t in times[2:])
    memory, handles = Memory(), w.DWORD()
    memory.size = ctypes.sizeof(memory)
    kernel.K32GetProcessMemoryInfo(handle, ctypes.byref(memory), memory.size)
    kernel.GetProcessHandleCount(handle, ctypes.byref(handles))
    return {"cpu": cpu, "private_mb": memory.private / 2**20, "set_mb": memory.set / 2**20, "handles": handles.value,
            "gdi": user.GetGuiResources(handle, 0), "user": user.GetGuiResources(handle, 1)}


def rest(exe, picture, minimized=False):
    """What it uses while nobody touches it."""
    proc, _ = start(exe)
    if minimized:
        time.sleep(3)
        user.ShowWindow(w.HWND(window(proc.pid)), 6)
    time.sleep(REST)
    first, begin = used(proc), time.perf_counter()
    if picture:
        from PIL import ImageGrab

        ImageGrab.grab().save(picture)
    time.sleep(WATCH)
    last, secs = used(proc), time.perf_counter() - begin
    end(proc)
    return {"cpu_percent_of_one_core": (last["cpu"] - first["cpu"]) / secs * 100, **last}


def main():
    exe, out = sys.argv[1:3]
    opened = []
    for _ in range(ROUNDS):
        proc, ms = start(exe)
        opened.append(ms)
        time.sleep(1)
        end(proc)
    # The welcome moves all the time, and a computer without a graphics card
    # draws it with its processor.
    welcome = rest(exe, None)
    with sqlite3.connect(os.path.join(os.path.expanduser("~"), ".vouy", "vouy.db")) as db:
        db.execute("INSERT OR REPLACE INTO prefs(key, value) VALUES('onboarded', 'true')")
    normal = rest(exe, sys.argv[3] if len(sys.argv) > 3 else None)
    small = rest(exe, None, minimized=True)
    warm = sorted(opened[1:])
    result = {"cold_ms": opened[0], "warm_median_ms": warm[len(warm) // 2], "warm_p95_ms": warm[int(len(warm) * 0.95)],
              "welcome": welcome, "window": normal, "minimized": small, "samples_ms": opened}
    with open(out, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=1)
    print(json.dumps({k: v for k, v in result.items() if k != "samples_ms"}, indent=1))


main()
