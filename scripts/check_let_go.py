"""Windows only: a key Vouy held goes up when Vouy is gone, and not before.

usage: check_let_go.py vouy-app.exe
"""

import ctypes
import subprocess
import sys
import time

user32 = ctypes.windll.user32
KEYS = {"shift": 0x10, "ctrl": 0x11, "w": 0x57}


def down(code):
    return bool(user32.GetAsyncKeyState(code) & 0x8000)


def helper():
    return subprocess.Popen([sys.argv[1], "let-go"], stdin=subprocess.PIPE)


def tell(p, line):
    p.stdin.write(line.encode() + b"\n")
    p.stdin.flush()


def main():
    for name, code in KEYS.items():
        p = helper()
        try:
            tell(p, "+" + name)
            user32.keybd_event(code, 0, 0, 0)
            time.sleep(0.4)
            assert down(code), f"{name} should still be held"
            begun = time.perf_counter()
            # What Windows does to the pipe when the app ends in any way.
            p.stdin.close()
            while down(code):
                assert time.perf_counter() - begun < 5, f"{name} stayed down"
                time.sleep(0.005)
            print(f"{name} went up {(time.perf_counter() - begun) * 1000:.0f} ms after the app was gone")
            assert p.wait(5) == 0
        finally:
            user32.keybd_event(code, 0, 2, 0)
            p.kill()
    # A key the app let go of itself is not touched, even if the person holds it.
    p = helper()
    try:
        tell(p, "+shift")
        tell(p, "-shift")
        user32.keybd_event(0x10, 0, 0, 0)
        p.stdin.close()
        p.wait(5)
        assert down(0x10), "the person's own key was let go"
    finally:
        user32.keybd_event(0x10, 0, 2, 0)
        p.kill()
    print("ok")


if __name__ == "__main__":
    main()
