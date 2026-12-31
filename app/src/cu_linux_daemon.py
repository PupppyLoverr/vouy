#!/usr/bin/env python3
"""
Vouy Linux Computer Use Daemon (Wayland + X11, KDE Plasma / GNOME / Hyprland / Sway).

Persistent JSON-lines stdin/stdout worker that provides:
- Wayland native input injection via org.freedesktop.portal.RemoteDesktop + ScreenCast
  (with persisted restore_token so permission is approved once), falling back to
  ydotool / wtype / xdotool when available, with cooldown backoff so failures never stall.
- Full window management across ALL apps (Firefox, Chrome, KDE, Electron, terminals)
  via persistent KWin Plasma 6 D-Bus (zero qdbus spawns), Hyprland hyprctl, Sway swaymsg,
  or X11 wmctrl/xdotool, with short TTL caching.
- Fast AT-SPI2 UI accessibility reading (deque BFS, visible-only pruning, window bounds)
  with graceful vision fallback when AT-SPI2 is absent.
- Full Glide hands parity: mouse_down, mouse_up, key_down, key_up, nudge, release_all,
  with automatic stuck-input release on teardown.
- Fast downscaled JPEG screenshots via mss / grim / spectacle / gnome-screenshot + PIL.
- Clipboard read/write via wl-copy / wl-paste / xclip / xsel.
"""
import atexit
import collections
import functools
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import urllib.request

HOME = os.path.expanduser("~")
VOUY_DIR = os.path.join(HOME, ".vouy")
CACHE_SCREEN = os.path.join(VOUY_DIR, "cache", "screen")
TOKEN_FILE = os.path.join(VOUY_DIR, "cu_portal_token")
os.makedirs(CACHE_SCREEN, exist_ok=True)

# X11 keysyms for common named keys (used by RemoteDesktop.NotifyKeyboardKeysym)
KEYSYMS = {
    "return": 0xFF0D, "enter": 0xFF0D, "kp_enter": 0xFF8D,
    "tab": 0xFF09, "iso_left_tab": 0xFE20,
    "escape": 0xFF1B, "esc": 0xFF1B,
    "backspace": 0xFF08, "delete": 0xFFFF, "del": 0xFFFF, "forwarddelete": 0xFFFF,
    "space": 0x0020,
    "left": 0xFF51, "up": 0xFF52, "right": 0xFF53, "down": 0xFF54,
    "home": 0xFF50, "end": 0xFF57, "page_up": 0xFF55, "pageup": 0xFF55,
    "page_down": 0xFF56, "pagedown": 0xFF56,
    "insert": 0xFF63,
    "ctrl": 0xFFE3, "control": 0xFFE3, "control_l": 0xFFE3,
    "shift": 0xFFE1, "shift_l": 0xFFE1,
    "alt": 0xFFE9, "alt_l": 0xFFE9, "option": 0xFFE9, "opt": 0xFFE9,
    "super": 0xFFEB, "meta": 0xFFEB, "cmd": 0xFFEB, "command": 0xFFEB, "win": 0xFFEB, "super_l": 0xFFEB,
    "f1": 0xFFBE, "f2": 0xFFBF, "f3": 0xFFC0, "f4": 0xFFC1,
    "f5": 0xFFC2, "f6": 0xFFC3, "f7": 0xFFC4, "f8": 0xFFC5,
    "f9": 0xFFC6, "f10": 0xFFC7, "f11": 0xFFC8, "f12": 0xFFC9,
    "plus": 0x002B, "minus": 0x002D, "equal": 0x003D, "slash": 0x002F,
    "comma": 0x002C, "period": 0x002E, "backslash": 0x005C,
    "semicolon": 0x003B, "apostrophe": 0x0027, "grave": 0x0060,
    "bracketleft": 0x005B, "bracketright": 0x005D,
}

# xdotool requires exact X11 keysym names for named keys
XDOTOOL_KEYS = {
    "return": "Return", "enter": "Return", "tab": "Tab",
    "escape": "Escape", "esc": "Escape",
    "backspace": "BackSpace", "delete": "Delete", "del": "Delete", "forwarddelete": "Delete",
    "space": "space",
    "left": "Left", "up": "Up", "right": "Right", "down": "Down",
    "home": "Home", "end": "End",
    "pageup": "Prior", "page_up": "Prior", "pagedown": "Next", "page_down": "Next",
    "insert": "Insert",
    "ctrl": "ctrl", "control": "ctrl", "shift": "shift",
    "alt": "alt", "option": "alt", "opt": "alt",
    "super": "super", "meta": "super", "cmd": "super", "command": "super", "win": "super",
    "plus": "plus", "+": "plus", "minus": "minus", "-": "minus",
    "equal": "equal", "=": "equal", "slash": "slash", "/": "slash",
    "comma": "comma", "period": "period",
}

WTYPE_MODS = {
    "ctrl": "ctrl", "control": "ctrl", "shift": "shift",
    "alt": "alt", "option": "alt", "opt": "alt",
    "super": "logo", "meta": "logo", "cmd": "logo", "command": "logo", "win": "logo",
}

# Linux input-event-codes.h mouse button constants
BTN_LEFT = 272
BTN_RIGHT = 273
BTN_MIDDLE = 274

BTN_MAP = {
    "left": (BTN_LEFT, "1", "0x40", "0x80", "0xC0"),
    "right": (BTN_RIGHT, "3", "0x41", "0x81", "0xC1"),
    "middle": (BTN_MIDDLE, "2", "0x42", "0x82", "0xC2"),
}


@functools.lru_cache(maxsize=64)
def has_bin(name: str) -> bool:
    return shutil.which(name) is not None


def is_wayland() -> bool:
    return bool(os.environ.get("WAYLAND_DISPLAY")) or os.environ.get("XDG_SESSION_TYPE", "").lower() == "wayland"


def split_combo(combo: str) -> list[str]:
    """Splits combos like 'ctrl+shift+t', 'ctrl++', 'ctrl+-' without dropping '+'."""
    s = (combo or "").strip()
    if not s:
        return []
    parts: list[str] = []
    while True:
        idx = s.find("+", 1)
        if idx == -1:
            if s.strip():
                parts.append(s.strip())
            break
        head = s[:idx].strip()
        if head:
            parts.append(head)
        s = s[idx + 1:]
        if not s:
            break
    return parts


def to_xdotool_combo(combo: str) -> str:
    parts = split_combo(combo)
    mapped = []
    for p in parts:
        low = p.lower()
        if low in XDOTOOL_KEYS:
            mapped.append(XDOTOOL_KEYS[low])
        elif re.match(r"^f([1-9]|1[0-2])$", low):
            mapped.append(low.upper())
        else:
            mapped.append(p)
    return "+".join(mapped)


def detect_screen_size() -> tuple[int, int]:
    probes = (
        ["kscreen-doctor", "-o"],
        ["wlr-randr"],
        ["hyprctl", "monitors"],
        ["xrandr", "--current"],
    )
    for cmd in probes:
        if not has_bin(cmd[0]):
            continue
        try:
            out = subprocess.check_output(cmd, stderr=subprocess.DEVNULL, text=True, timeout=1.5)
            for m in re.finditer(r"(\d{3,5})x(\d{3,5})", out):
                w, h = int(m.group(1)), int(m.group(2))
                if 640 <= w <= 16384 and 480 <= h <= 16384:
                    return w, h
        except Exception:
            pass
    return 1920, 1080


class PortalInput:
    """Persistent org.freedesktop.portal.RemoteDesktop + ScreenCast session."""

    def __init__(self):
        self.bus = None
        self.rd = None
        self.sc = None
        self.session = None
        self.stream_id = None
        self.stream_w = 1920
        self.stream_h = 1080
        self.last_error = ""
        self._dbus_mod = None
        self._glib = None
        self._fail_until = 0.0

    def _init_dbus(self) -> bool:
        if self.bus is not None:
            return True
        try:
            import dbus
            import dbus.mainloop.glib
            from gi.repository import GLib
            dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
            self._dbus_mod = dbus
            self._glib = GLib
            self.bus = dbus.SessionBus()
            obj = self.bus.get_object("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop")
            self.rd = dbus.Interface(obj, "org.freedesktop.portal.RemoteDesktop")
            self.sc = dbus.Interface(obj, "org.freedesktop.portal.ScreenCast")
            return True
        except Exception as e:
            self.last_error = f"D-Bus portal init failed: {e}"
            return False

    def _call_request(self, fn, *args, timeout: float = 25.0):
        result = {"done": False, "code": -1, "res": {}, "timed_out": False}
        loop = self._glib.MainLoop()

        handle_token = None
        for a in args:
            if isinstance(a, dict) and "handle_token" in a:
                handle_token = str(a["handle_token"])
                break
        sender = self.bus.get_unique_name().lstrip(":").replace(".", "_")
        expected_path = f"/org/freedesktop/portal/desktop/request/{sender}/{handle_token}" if handle_token else None

        def on_response(response_code, results):
            result["done"] = True
            result["code"] = int(response_code)
            result["res"] = dict(results)
            loop.quit()

        sig = None
        if expected_path:
            sig = self.bus.add_signal_receiver(
                on_response,
                signal_name="Response",
                dbus_interface="org.freedesktop.portal.Request",
                bus_name="org.freedesktop.portal.Desktop",
                path=expected_path,
            )

        req_path = fn(*args)
        if sig is None or str(req_path) != expected_path:
            if sig is not None:
                sig.remove()
            sig = self.bus.add_signal_receiver(
                on_response,
                signal_name="Response",
                dbus_interface="org.freedesktop.portal.Request",
                bus_name="org.freedesktop.portal.Desktop",
                path=req_path,
            )

        def on_timeout():
            if not result["done"]:
                result["timed_out"] = True
                loop.quit()
            return False

        tid = self._glib.timeout_add(int(timeout * 1000), on_timeout)
        try:
            if not result["done"]:
                loop.run()
        finally:
            if not result["timed_out"]:
                try:
                    self._glib.source_remove(tid)
                except Exception:
                    pass
            try:
                sig.remove()
            except Exception:
                pass
        if not result["done"]:
            raise RuntimeError("Portal permission dialog timed out")
        if result["code"] != 0:
            raise RuntimeError(f"Portal request declined or failed (code={result['code']})")
        return result["res"]

    def ensure_connected(self) -> bool:
        if not is_wayland():
            return False
        if self.session is not None:
            return True
        now = time.monotonic()
        if now < self._fail_until:
            return False
        if not self._init_dbus():
            self._fail_until = now + 30.0
            return False
        dbus = self._dbus_mod
        try:
            tok = f"vouy_{int(time.time() * 1000)}"
            res = self._call_request(
                self.rd.CreateSession,
                dbus.Dictionary({"handle_token": f"h1_{tok}", "session_handle_token": tok}, signature="sv"),
                timeout=6.0,
            )
            sess = str(res.get("session_handle", ""))
            if not sess:
                raise RuntimeError("Portal returned empty session_handle")

            saved_token = ""
            if os.path.isfile(TOKEN_FILE):
                try:
                    with open(TOKEN_FILE, "r", encoding="utf-8") as f:
                        saved_token = f.read().strip()
                except Exception:
                    saved_token = ""

            sel_opts = {
                "handle_token": f"h2_{tok}",
                "types": dbus.UInt32(3),         # KEYBOARD (1) | POINTER (2)
                "persist_mode": dbus.UInt32(2),  # Persist until explicitly revoked
            }
            if saved_token:
                sel_opts["restore_token"] = dbus.String(saved_token)
            self._call_request(
                self.rd.SelectDevices,
                dbus.ObjectPath(sess),
                dbus.Dictionary(sel_opts, signature="sv"),
                timeout=6.0,
            )

            try:
                sc_opts = {
                    "handle_token": f"h3_{tok}",
                    "types": dbus.UInt32(1),        # MONITOR
                    "multiple": dbus.Boolean(False),
                    "cursor_mode": dbus.UInt32(2),
                    "persist_mode": dbus.UInt32(2),
                }
                if saved_token:
                    sc_opts["restore_token"] = dbus.String(saved_token)
                self._call_request(
                    self.sc.SelectSources,
                    dbus.ObjectPath(sess),
                    dbus.Dictionary(sc_opts, signature="sv"),
                    timeout=6.0,
                )
            except Exception:
                pass

            start_res = self._call_request(
                self.rd.Start,
                dbus.ObjectPath(sess),
                "",
                dbus.Dictionary({"handle_token": f"h4_{tok}"}, signature="sv"),
                timeout=30.0,
            )
            new_token = str(start_res.get("restore_token", ""))
            if new_token:
                try:
                    with open(TOKEN_FILE, "w", encoding="utf-8") as f:
                        f.write(new_token)
                    os.chmod(TOKEN_FILE, 0o600)
                except Exception:
                    pass

            streams = start_res.get("streams", [])
            if streams:
                node_id, props = streams[0]
                self.stream_id = int(node_id)
                sz = props.get("size")
                if sz and len(sz) == 2 and int(sz[0]) > 0 and int(sz[1]) > 0:
                    self.stream_w, self.stream_h = int(sz[0]), int(sz[1])
            else:
                self.stream_w, self.stream_h = detect_screen_size()

            self.session = dbus.ObjectPath(sess)
            self.last_error = ""
            self._fail_until = 0.0
            return True
        except Exception as e:
            self.last_error = str(e)
            self.session = None
            # Cooldown so subsequent calls fall back to ydotool/wtype immediately without stalling
            self._fail_until = time.monotonic() + 30.0
            if "declined" in self.last_error.lower() or "failed" in self.last_error.lower():
                try:
                    if os.path.isfile(TOKEN_FILE):
                        os.remove(TOKEN_FILE)
                except Exception:
                    pass
            return False

    def _guard(self, fn):
        try:
            fn()
        except Exception as e:
            if "DBus" in type(e).__name__ or "org.freedesktop" in str(e):
                self.session = None
                self._fail_until = 0.0
            raise

    def move_abs(self, x_px: float, y_px: float):
        dbus = self._dbus_mod
        empty = dbus.Dictionary({}, signature="sv")
        def _do():
            if self.stream_id is not None:
                self.rd.NotifyPointerMotionAbsolute(
                    self.session, empty, dbus.UInt32(self.stream_id), dbus.Double(x_px), dbus.Double(y_px)
                )
            else:
                self.rd.NotifyPointerMotion(self.session, empty, dbus.Double(-10000.0), dbus.Double(-10000.0))
                self.rd.NotifyPointerMotion(self.session, empty, dbus.Double(x_px), dbus.Double(y_px))
        self._guard(_do)

    def move_rel(self, dx: float, dy: float):
        dbus = self._dbus_mod
        empty = dbus.Dictionary({}, signature="sv")
        self._guard(lambda: self.rd.NotifyPointerMotion(self.session, empty, dbus.Double(dx), dbus.Double(dy)))

    def click_button(self, btn: int, count: int = 1, hold_ms: int = 25):
        dbus = self._dbus_mod
        empty = dbus.Dictionary({}, signature="sv")
        hold_s = max(0.006, min(0.25, hold_ms / 1000.0))
        def _do():
            for _ in range(count):
                self.rd.NotifyPointerButton(self.session, empty, dbus.Int32(btn), dbus.UInt32(1))
                time.sleep(hold_s)
                self.rd.NotifyPointerButton(self.session, empty, dbus.Int32(btn), dbus.UInt32(0))
                if count > 1:
                    time.sleep(0.05)
        self._guard(_do)

    def button_state(self, btn: int, pressed: bool):
        dbus = self._dbus_mod
        empty = dbus.Dictionary({}, signature="sv")
        self._guard(lambda: self.rd.NotifyPointerButton(self.session, empty, dbus.Int32(btn), dbus.UInt32(1 if pressed else 0)))

    def scroll(self, dy: int, dx: int = 0):
        dbus = self._dbus_mod
        empty = dbus.Dictionary({}, signature="sv")
        def _do():
            if dy != 0:
                steps = max(1, min(20, abs(dy) // 80 or 1))
                signed = steps if dy < 0 else -steps
                self.rd.NotifyPointerAxisDiscrete(self.session, empty, dbus.UInt32(0), dbus.Int32(signed))
            if dx != 0:
                steps = max(1, min(20, abs(dx) // 80 or 1))
                signed = steps if dx > 0 else -steps
                self.rd.NotifyPointerAxisDiscrete(self.session, empty, dbus.UInt32(1), dbus.Int32(signed))
        self._guard(_do)

    def _char_to_keysym(self, ch: str) -> int:
        cp = ord(ch)
        if ch == "\n":
            return 0xFF0D
        if ch == "\t":
            return 0xFF09
        if 0x20 <= cp <= 0x7E:
            return cp
        return 0x01000000 | cp

    def _combo_syms(self, combo: str) -> list[int]:
        parts = split_combo(combo)
        syms = []
        for p in parts:
            low = p.lower()
            if low in KEYSYMS:
                syms.append(KEYSYMS[low])
            elif len(p) == 1:
                syms.append(self._char_to_keysym(p))
            else:
                syms.append(KEYSYMS.get(low, ord(p[0])))
        return syms

    def key_state(self, combo: str, pressed: bool):
        dbus = self._dbus_mod
        empty = dbus.Dictionary({}, signature="sv")
        syms = self._combo_syms(combo)
        if not syms:
            return
        state = dbus.UInt32(1 if pressed else 0)
        order = syms if pressed else list(reversed(syms))
        def _do():
            for s in order:
                self.rd.NotifyKeyboardKeysym(self.session, empty, dbus.Int32(s), state)
        self._guard(_do)

    def key_combo(self, combo: str, hold_ms: int = 12):
        dbus = self._dbus_mod
        empty = dbus.Dictionary({}, signature="sv")
        syms = self._combo_syms(combo)
        if not syms:
            return
        hold_s = max(0.008, min(0.25, hold_ms / 1000.0))
        def _do():
            for s in syms:
                self.rd.NotifyKeyboardKeysym(self.session, empty, dbus.Int32(s), dbus.UInt32(1))
                time.sleep(0.01)
            if hold_s > 0.012:
                time.sleep(hold_s - 0.01)
            for s in reversed(syms):
                self.rd.NotifyKeyboardKeysym(self.session, empty, dbus.Int32(s), dbus.UInt32(0))
                time.sleep(0.01)
        self._guard(_do)

    def type_text(self, text: str):
        dbus = self._dbus_mod
        empty = dbus.Dictionary({}, signature="sv")
        if (len(text) > 48 or "\n" in text or any(ord(c) > 127 for c in text)) and has_bin("wl-copy"):
            subprocess.run(["wl-copy", "--"], input=text.encode("utf-8"), check=False, timeout=2.0)
            time.sleep(0.03)
            self.key_combo("ctrl+v")
            return
        def _do():
            for ch in text:
                sym = self._char_to_keysym(ch)
                self.rd.NotifyKeyboardKeysym(self.session, empty, dbus.Int32(sym), dbus.UInt32(1))
                self.rd.NotifyKeyboardKeysym(self.session, empty, dbus.Int32(sym), dbus.UInt32(0))
                time.sleep(0.006)
        self._guard(_do)


class LinuxComputerUse:
    def __init__(self):
        self.portal = PortalInput()
        self.screen_w, self.screen_h = detect_screen_size()
        self._screen_ts = time.monotonic()
        self._wins_cache: list[dict] = []
        self._wins_ts = 0.0
        self._apps_cache: set[str] | None = None
        self._apps_ts = 0.0
        self._last_xy: tuple[float, float] | None = None
        self._held_buttons: set[str] = set()
        self._held_keys: set[str] = set()
        # Persistent D-Bus + KWin scripting state (eliminates 3x qdbus spawns per call!)
        self._kwin_ready: bool | None = None
        self._kwin_bus = None
        self._kwin_glib = None
        self._kwin_scripting = None
        self._kwin_svc_name = None
        self._kwin_bus_name = None
        self._kwin_recv = None
        self._kwin_result: dict = {"payload": None, "loop": None}
        self._wm = self._detect_wm()

    def _detect_wm(self) -> str:
        if os.environ.get("HYPRLAND_INSTANCE_SIGNATURE") and has_bin("hyprctl"):
            return "hyprland"
        if os.environ.get("SWAYSOCK") and has_bin("swaymsg"):
            return "sway"
        desktop = (os.environ.get("XDG_CURRENT_DESKTOP") or "").lower()
        if "kde" in desktop or "plasma" in desktop:
            if self._init_kwin_dbus():
                return "kwin"
        if not is_wayland() and has_bin("wmctrl"):
            return "x11"
        if self._init_kwin_dbus():
            return "kwin"
        if has_bin("hyprctl"):
            return "hyprland"
        if has_bin("swaymsg"):
            return "sway"
        if has_bin("wmctrl"):
            return "x11"
        return "none"

    def _init_kwin_dbus(self) -> bool:
        if self._kwin_ready is not None:
            return self._kwin_ready
        try:
            import dbus
            import dbus.service
            import dbus.mainloop.glib
            from gi.repository import GLib
            dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
            bus = dbus.SessionBus()
            if not bus.name_has_owner("org.kde.KWin"):
                self._kwin_ready = False
                return False
            obj = bus.get_object("org.kde.KWin", "/Scripting")
            scripting = dbus.Interface(obj, "org.kde.kwin.Scripting")
            svc_name = f"uy.vo.VouyKWin{os.getpid()}"
            bus_name = dbus.service.BusName(svc_name, bus)
            res_box = self._kwin_result

            class _KWinReceiver(dbus.service.Object):
                @dbus.service.method(svc_name, in_signature="s", out_signature="")
                def report(self, data):
                    res_box["payload"] = str(data)
                    lp = res_box.get("loop")
                    if lp is not None:
                        lp.quit()

            self._kwin_bus = bus
            self._kwin_glib = GLib
            self._kwin_scripting = scripting
            self._kwin_svc_name = svc_name
            self._kwin_bus_name = bus_name
            self._kwin_recv = _KWinReceiver(bus, "/Result")
            self._kwin_ready = True
            return True
        except Exception:
            self._kwin_ready = False
            return False

    def _refresh_screen_size(self) -> tuple[int, int]:
        if self.portal.session:
            return self.portal.stream_w, self.portal.stream_h
        now = time.monotonic()
        if now - self._screen_ts > 5.0:
            self.screen_w, self.screen_h = detect_screen_size()
            self._screen_ts = now
        return self.screen_w, self.screen_h

    def _resolve_xy(self, x, y) -> tuple[float, float]:
        sw, sh = self._refresh_screen_size()
        try:
            fx = float(x if x is not None else 0.5)
            fy = float(y if y is not None else 0.5)
        except (TypeError, ValueError):
            fx, fy = 0.5, 0.5
        if fx != fx or fy != fy:  # NaN guard
            fx, fy = 0.5, 0.5
        if 0.0 <= fx <= 1.0 and 0.0 <= fy <= 1.0:
            return fx * sw, fy * sh
        return max(0.0, min(sw - 1.0, fx)), max(0.0, min(sh - 1.0, fy))

    # --- Window Management (Persistent KWin D-Bus, Hyprland, Sway, X11 wmctrl) ---
    def _kwin_eval(self, js_body: str, timeout: float = 1.8):
        """Run a KWin Plasma 6 script directly over our persistent D-Bus session (0 qdbus spawns)."""
        if not self._init_kwin_dbus():
            return None
        tf_path = None
        plugin_name = f"vouy_cu_{int(time.monotonic() * 1000000) % 10000000}"
        try:
            svc = self._kwin_svc_name
            script_code = (
                f"var __out = (function(){{ {js_body} }})();\n"
                f"callDBus('{svc}', '/Result', '{svc}', 'report', JSON.stringify(__out));\n"
            )
            with tempfile.NamedTemporaryFile("w", suffix=".js", delete=False, encoding="utf-8") as tf:
                tf.write(script_code)
                tf_path = tf.name

            loop = self._kwin_glib.MainLoop()
            self._kwin_result["payload"] = None
            self._kwin_result["loop"] = loop
            timed_out = {"v": False}

            def on_timeout():
                if self._kwin_result["payload"] is None:
                    timed_out["v"] = True
                    loop.quit()
                return False

            self._kwin_scripting.loadScript(tf_path, plugin_name)
            self._kwin_scripting.start()
            tid = self._kwin_glib.timeout_add(int(timeout * 1000), on_timeout)
            try:
                if self._kwin_result["payload"] is None:
                    loop.run()
            finally:
                self._kwin_result["loop"] = None
                if not timed_out["v"]:
                    try:
                        self._kwin_glib.source_remove(tid)
                    except Exception:
                        pass
                try:
                    self._kwin_scripting.unloadScript(plugin_name)
                except Exception:
                    pass

            if self._kwin_result["payload"] is not None:
                return json.loads(self._kwin_result["payload"])
        except Exception:
            return None
        finally:
            if tf_path:
                try:
                    os.unlink(tf_path)
                except Exception:
                    pass
        return None

    def _sway_collect(self, node: dict, out: list[dict]):
        if not isinstance(node, dict):
            return
        if node.get("pid") and (node.get("name") or node.get("app_id")):
            rect = node.get("rect") or {}
            wp = node.get("window_properties") or {}
            out.append({
                "id": node.get("id"),
                "title": str(node.get("name") or ""),
                "app": str(node.get("app_id") or wp.get("class") or ""),
                "pid": int(node.get("pid") or 0),
                "active": bool(node.get("focused")),
                "x": int(rect.get("x", 0)),
                "y": int(rect.get("y", 0)),
                "width": int(rect.get("width", 0)),
                "height": int(rect.get("height", 0)),
            })
        for key in ("nodes", "floating_nodes"):
            for child in node.get(key) or []:
                self._sway_collect(child, out)

    def list_windows(self, force: bool = False) -> list[dict]:
        now = time.monotonic()
        if not force and self._wins_cache and (now - self._wins_ts) < 0.25:
            return self._wins_cache

        wins: list[dict] = []
        if self._wm == "kwin":
            kwin = self._kwin_eval("""
                var list = workspace.windowList ? workspace.windowList() : (workspace.clientList ? workspace.clientList() : []);
                var out = [];
                for (var i = 0; i < list.length; i++) {
                    var w = list[i];
                    if (!w || w.skipTaskbar || w.specialWindow) continue;
                    var g = w.frameGeometry || w.geometry || {x:0,y:0,width:0,height:0};
                    out.push({
                        title: String(w.caption || ""),
                        app: String(w.resourceClass || w.resourceName || ""),
                        pid: Number(w.pid || 0),
                        active: Boolean(workspace.activeWindow === w),
                        minimized: Boolean(w.minimized),
                        x: Math.round(g.x), y: Math.round(g.y),
                        width: Math.round(g.width), height: Math.round(g.height)
                    });
                }
                return out;
            """)
            if isinstance(kwin, list):
                wins = kwin

        elif self._wm == "hyprland" and has_bin("hyprctl"):
            try:
                raw = subprocess.check_output(["hyprctl", "clients", "-j"], stderr=subprocess.DEVNULL, text=True, timeout=1.5)
                arr = json.loads(raw)
                wins = [{
                    "title": w.get("title", ""),
                    "app": w.get("class", ""),
                    "pid": w.get("pid", 0),
                    "active": bool(w.get("focusHistoryID") == 0),
                    "x": (w.get("at") or [0, 0])[0],
                    "y": (w.get("at") or [0, 0])[1],
                    "width": (w.get("size") or [0, 0])[0],
                    "height": (w.get("size") or [0, 0])[1],
                } for w in arr if isinstance(w, dict)]
            except Exception:
                pass

        elif self._wm == "sway" and has_bin("swaymsg"):
            try:
                raw = subprocess.check_output(["swaymsg", "-t", "get_tree"], stderr=subprocess.DEVNULL, text=True, timeout=1.5)
                self._sway_collect(json.loads(raw), wins)
            except Exception:
                pass

        if not wins and has_bin("wmctrl"):
            try:
                raw = subprocess.check_output(["wmctrl", "-lpG"], stderr=subprocess.DEVNULL, text=True, timeout=1.5)
                active_hex = ""
                if has_bin("xdotool"):
                    try:
                        aid = subprocess.check_output(["xdotool", "getactivewindow"], stderr=subprocess.DEVNULL, text=True, timeout=0.8).strip()
                        if aid.isdigit():
                            active_hex = f"0x{int(aid):08x}"
                    except Exception:
                        pass
                for line in raw.splitlines():
                    parts = line.split(None, 7)
                    if len(parts) >= 8:
                        wid = parts[0].lower()
                        wins.append({
                            "id": parts[0],
                            "pid": int(parts[2]) if parts[2].isdigit() else 0,
                            "active": bool(active_hex and wid == active_hex),
                            "x": int(parts[3]), "y": int(parts[4]),
                            "width": int(parts[5]), "height": int(parts[6]),
                            "title": parts[7].strip(),
                            "app": "",
                        })
            except Exception:
                pass

        self._wins_cache = wins
        self._wins_ts = now
        return wins

    def _invalidate_windows(self):
        self._wins_ts = 0.0

    def window_action(self, target: str, win_op: str = "focus", bounds: dict | None = None) -> dict:
        needle = target.strip().lower()
        if not needle:
            return {"ok": False, "error": "Missing app or window title"}
        self._invalidate_windows()

        if self._wm == "kwin":
            esc = json.dumps(needle)
            op_js = json.dumps(win_op.lower())
            b_js = json.dumps(bounds or {})
            res = self._kwin_eval(f"""
                var needle = {esc};
                var op = {op_js};
                var b = {b_js};
                var list = workspace.windowList ? workspace.windowList() : (workspace.clientList ? workspace.clientList() : []);
                var hit = null;
                for (var i = 0; i < list.length; i++) {{
                    var w = list[i];
                    if (!w || w.specialWindow) continue;
                    var cap = String(w.caption || "").toLowerCase();
                    var cls = String(w.resourceClass || "").toLowerCase();
                    var resn = String(w.resourceName || "").toLowerCase();
                    if (cap.indexOf(needle) !== -1 || cls.indexOf(needle) !== -1 || resn.indexOf(needle) !== -1) {{
                        hit = w;
                        break;
                    }}
                }}
                if (!hit) return {{ok: false, error: "Window not found: " + needle}};
                if (op === "close") {{
                    hit.closeWindow();
                }} else if (op === "minimize") {{
                    hit.minimized = true;
                }} else if (op === "maximize") {{
                    hit.minimized = false;
                    workspace.activeWindow = hit;
                    if (hit.setMaximize) hit.setMaximize(true, true);
                }} else if (op === "move_resize" && b.width && b.height) {{
                    hit.minimized = false;
                    workspace.activeWindow = hit;
                    hit.frameGeometry = {{x: Number(b.x||0), y: Number(b.y||0), width: Number(b.width), height: Number(b.height)}};
                }} else {{
                    hit.minimized = false;
                    workspace.activeWindow = hit;
                }}
                var g = hit.frameGeometry || {{x:0,y:0,width:0,height:0}};
                return {{ok: true, title: String(hit.caption || ""), app: String(hit.resourceClass || ""), x: Math.round(g.x), y: Math.round(g.y), width: Math.round(g.width), height: Math.round(g.height)}};
            """)
            if isinstance(res, dict):
                return res

        if self._wm == "hyprland" and has_bin("hyprctl"):
            try:
                cmd = ["hyprctl", "dispatch", "closewindow" if win_op == "close" else "focuswindow", f"class:.*{needle}.*"]
                r = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
                return {"ok": r.returncode == 0, "focused": target}
            except Exception as e:
                return {"ok": False, "error": str(e)}

        if self._wm == "sway" and has_bin("swaymsg"):
            wins = self.list_windows(force=True)
            hit = next((w for w in wins if needle in w.get("title", "").lower() or needle in w.get("app", "").lower()), None)
            if hit and hit.get("id") is not None:
                try:
                    op_cmd = "kill" if win_op == "close" else "focus"
                    r = subprocess.run(["swaymsg", f"[con_id={hit['id']}]", op_cmd], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
                    return {"ok": r.returncode == 0, "title": hit.get("title", ""), "app": hit.get("app", "")}
                except Exception as e:
                    return {"ok": False, "error": str(e)}

        if has_bin("wmctrl"):
            try:
                flag = "-c" if win_op == "close" else "-a"
                ok = subprocess.run(["wmctrl", flag, target], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0).returncode == 0
                return {"ok": ok, "target": target}
            except Exception as e:
                return {"ok": False, "error": str(e)}
        return {"ok": False, "error": f"Could not {win_op} window '{target}'"}

    # --- Fast AT-SPI2 UI Tree Reader ---
    def read_ui(self, app_filter: str = "", max_items: int = 80) -> dict:
        elements = []
        active_app = ""
        try:
            import pyatspi
            desktop = pyatspi.Registry.getDesktop(0)
            filt = app_filter.strip().lower()
            sw, sh = self._refresh_screen_size()
            deadline = time.monotonic() + 0.55

            def walk(node, depth=0):
                if len(elements) >= max_items or depth > 14 or node is None or time.monotonic() >= deadline:
                    return
                try:
                    role = node.getRoleName()
                    state = node.getState()
                    if state.contains(pyatspi.STATE_DEFUNCT):
                        return
                    # Skip hidden subtrees early so giant browsers don't burn the budget on background tabs
                    if depth > 2 and not state.contains(pyatspi.STATE_SHOWING) and role not in ("application", "frame", "panel", "filler", "scroll pane", "document web"):
                        return
                    name = (node.name or "").strip()
                    text_val = ""
                    interesting = role in (
                        "push button", "toggle button", "radio button", "check box",
                        "link", "menu item", "page tab", "entry", "text", "password text",
                        "combo box", "list item", "tree item", "heading", "document web",
                        "label", "table cell", "icon",
                    )
                    if interesting and role in ("entry", "text", "heading", "label", "link"):
                        try:
                            ti = node.queryText()
                            if ti and ti.characterCount > 0:
                                text_val = ti.getText(0, min(140, ti.characterCount)).strip()
                        except Exception:
                            pass
                    if interesting and (name or text_val):
                        try:
                            comp = node.queryComponent()
                            ext = comp.getExtents(pyatspi.DESKTOP_COORDS)
                            if ext.width > 2 and ext.height > 2 and ext.x >= -10 and ext.y >= -10:
                                cx = ext.x + ext.width / 2.0
                                cy = ext.y + ext.height / 2.0
                                item = {
                                    "role": role,
                                    "name": name[:80],
                                    "cx": round(cx),
                                    "cy": round(cy),
                                    "norm_x": round(cx / max(1, sw), 4),
                                    "norm_y": round(cy / max(1, sh), 4),
                                    "w": ext.width,
                                    "h": ext.height,
                                }
                                if text_val and text_val != name:
                                    item["text"] = text_val[:100]
                                elements.append(item)
                        except Exception:
                            pass
                    n = min(node.childCount, 40)
                    for i in range(n):
                        if len(elements) >= max_items or time.monotonic() >= deadline:
                            break
                        walk(node.getChildAtIndex(i), depth + 1)
                except Exception:
                    return

            for app in desktop:
                if app is None or time.monotonic() >= deadline:
                    continue
                aname = (app.name or "").strip()
                if filt and filt not in aname.lower():
                    continue
                if not active_app:
                    active_app = aname
                walk(app, 0)
                if len(elements) >= max_items:
                    break
        except Exception as e:
            return {"ok": False, "error": f"AT-SPI2 unavailable: {e}", "elements": []}

        return {"ok": True, "app": active_app, "count": len(elements), "elements": elements}

    def _front(self, wins: list[dict] | None = None) -> dict:
        """The window to work in: the active one, or the first one that is not Vouy."""
        if wins is None:
            wins = self.list_windows()
        mine = lambda w: "vouy" in str(w.get("app", "")).lower()
        active = next((w for w in wins if w.get("active")), None)
        if active and not mine(active):
            return active
        return next((w for w in wins if not mine(w)), active or {})

    def _make_ready(self):
        """Keys and clicks must land in that window, not in Vouy."""
        wins = self.list_windows()
        active = next((w for w in wins if w.get("active")), None)
        if active and "vouy" in str(active.get("app", "")).lower():
            to = self._front(wins)
            if to and to is not active and (to.get("title") or to.get("app")):
                self.window_action(str(to.get("title") or to.get("app")), "focus")
                time.sleep(0.08)

    def scene(self) -> dict:
        """The window in front with what can be used in it (fast deque BFS + window geometry)."""
        win = self._front()
        app_name, title = str(win.get("app") or ""), str(win.get("title") or "")
        win_rect = [
            float(win.get("x") or 0),
            float(win.get("y") or 0),
            float(win.get("width") or win.get("w") or 0),
            float(win.get("height") or win.get("h") or 0),
        ]
        try:
            import pyatspi
            desktop = pyatspi.Registry.getDesktop(0)
        except Exception:
            # Graceful fallback: empty controls lets Glide seamlessly use vision instead of aborting.
            return {"ok": True, "app": app_name, "title": title, "window": win_rect, "elements": []}

        kinds = {
            "push button", "button", "toggle button", "radio button", "check box", "link", "menu item", "page tab",
            "entry", "text", "password text", "combo box", "list item", "tree item", "table cell", "slider", "heading", "label",
        }
        containers = {"application", "frame", "panel", "filler", "scroll pane", "document web", "page tab list", "tool bar", "menu bar"}
        frames = []
        try:
            for app in desktop:
                if app is None or "vouy" in (app.name or "").lower():
                    continue
                for i in range(min(app.childCount, 20)):
                    try:
                        frame = app.getChildAtIndex(i)
                        if frame is None:
                            continue
                        on = frame.getState().contains(pyatspi.STATE_ACTIVE)
                        score = 2 * int(bool(title) and (frame.name or "") == title) + int(on)
                        frames.append((score, len(frames), frame, app.name or ""))
                    except Exception:
                        continue
        except Exception:
            return {"ok": True, "app": app_name, "title": title, "window": win_rect, "elements": []}

        best = max(frames, key=lambda f: (f[0], -f[1]), default=None)
        out, texts, end = [], 0, time.monotonic() + 0.40
        queue = collections.deque([(best[2], 0)]) if best and best[0] > 0 else collections.deque()
        while queue and len(out) < 200 and time.monotonic() < end:
            node, depth = queue.popleft()
            if depth > 18:
                continue
            try:
                role, state = node.getRoleName(), node.getState()
                if state.contains(pyatspi.STATE_DEFUNCT):
                    continue
                showing = state.contains(pyatspi.STATE_SHOWING)
                if not showing and depth > 1 and role not in containers:
                    continue
                if role in kinds and showing:
                    box = node.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
                    name = (node.name or node.description or "").strip()
                    value = ""
                    field = role in ("entry", "text")
                    if field:
                        try:
                            text_iface = node.queryText()
                            if text_iface and text_iface.characterCount > 0:
                                value = text_iface.getText(0, min(90, text_iface.characterCount)).strip()
                        except Exception:
                            pass
                    plain = role in ("heading", "label")
                    texts += plain
                    if box.width > 3 and box.height > 3 and (name or field or role == "password text") and not (plain and texts > 45):
                        out.append({
                            "role": "statictext" if plain else role,
                            "name": name[:90],
                            "value": value,
                            "focused": state.contains(pyatspi.STATE_FOCUSED),
                            "cx": round(box.x + box.width / 2),
                            "cy": round(box.y + box.height / 2),
                            "w": int(box.width),
                            "h": int(box.height),
                        })
                if depth < 18:
                    for i in range(min(node.childCount, 80)):
                        c = node.getChildAtIndex(i)
                        if c is not None:
                            queue.append((c, depth + 1))
            except Exception:
                continue
        return {
            "ok": True,
            "app": app_name or (best[3] if best and best[0] > 0 else ""),
            "title": title,
            "window": win_rect,
            "elements": out,
        }

    def has_app(self, name: str) -> bool:
        low = name.strip().lower()
        if not low or "/" in low:
            return False
        if has_bin(low):
            return True
        now = time.monotonic()
        if self._apps_cache is None or (now - self._apps_ts) > 30.0:
            found: set[str] = set()
            dirs = os.environ.get("XDG_DATA_DIRS", "/usr/local/share:/usr/share").split(":")
            dirs += [os.path.expanduser("~/.local/share"), "/var/lib/flatpak/exports/share"]
            for base in dirs:
                try:
                    for entry in os.scandir(os.path.join(base, "applications")):
                        if entry.name.endswith(".desktop"):
                            found.add(entry.name[:-8].lower())
                            try:
                                with open(entry.path, encoding="utf-8", errors="ignore") as f:
                                    for idx, line in enumerate(f):
                                        if idx >= 50:
                                            break
                                        if line.startswith("Name="):
                                            found.add(line[5:].strip().lower())
                                            break
                            except OSError:
                                continue
                except OSError:
                    continue
            self._apps_cache = found
            self._apps_ts = now
        return low in self._apps_cache

    # --- Fast Downscaled Screenshot ---
    def screenshot(self, max_width: int = 1280) -> dict:
        max_width = max(320, min(3840, int(max_width or 1280)))
        ts = int(time.time() * 1000)
        out_jpg = os.path.join(CACHE_SCREEN, f"screen-{ts}.jpg")
        raw_png = os.path.join(CACHE_SCREEN, f"raw-{ts}.png")
        sw, sh = self._refresh_screen_size()
        out_w, out_h = sw, sh
        final_path = None

        # Fast path 1: in-memory X11 capture via mss (~12ms, zero subprocesses)
        if not is_wayland():
            try:
                import mss
                from PIL import Image
                with mss.mss() as sct:
                    mon = sct.monitors[1] if len(sct.monitors) > 1 else sct.monitors[0]
                    shot = sct.grab(mon)
                    img = Image.frombytes("RGB", shot.size, shot.bgra, "raw", "BGRX")
                    sw, sh = img.size
                    self.screen_w, self.screen_h = sw, sh
                    self._screen_ts = time.monotonic()
                    if max_width > 0 and sw > max_width:
                        scale = max_width / float(sw)
                        img = img.resize((max_width, max(1, int(sh * scale))), Image.Resampling.BILINEAR)
                    out_w, out_h = img.size
                    img.save(out_jpg, "JPEG", quality=78)
                    final_path = out_jpg
            except Exception:
                final_path = None

        # Fast path 2: CLI screenshot tools (prefer direct JPEG when supported)
        if final_path is None:
            attempts = [
                (["grim", "-t", "jpeg", "-q", "78", out_jpg], out_jpg),
                (["spectacle", "-b", "-n", "-f", "-o", out_jpg], out_jpg),
                (["grim", raw_png], raw_png),
                (["spectacle", "-b", "-n", "-f", "-o", raw_png], raw_png),
                (["gnome-screenshot", "-f", raw_png], raw_png),
                (["scrot", "-q", "78", out_jpg], out_jpg),
                (["scrot", raw_png], raw_png),
                (["import", "-window", "root", raw_png], raw_png),
            ]
            captured_path = None
            for cmd, target in attempts:
                if not has_bin(cmd[0]):
                    continue
                try:
                    st = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=4.0)
                    if st.returncode == 0 and os.path.isfile(target) and os.path.getsize(target) > 0:
                        captured_path = target
                        break
                except Exception:
                    continue
            if not captured_path:
                return {"ok": False, "error": "No screenshot tool succeeded (tried mss, grim, spectacle, gnome-screenshot, scrot, import)."}

            final_path = captured_path
            try:
                from PIL import Image
                with Image.open(captured_path) as img:
                    sw, sh = img.size
                    self.screen_w, self.screen_h = sw, sh
                    self._screen_ts = time.monotonic()
                    need_resize = max_width > 0 and sw > max_width
                    if need_resize or captured_path != out_jpg:
                        if need_resize:
                            scale = max_width / float(sw)
                            img = img.resize((max_width, max(1, int(sh * scale))), Image.Resampling.BILINEAR)
                        out_w, out_h = img.size
                        img.convert("RGB").save(out_jpg, "JPEG", quality=78)
                        final_path = out_jpg
                    else:
                        out_w, out_h = sw, sh
            except Exception:
                pass
            finally:
                if final_path != raw_png and os.path.isfile(raw_png):
                    try:
                        os.unlink(raw_png)
                    except Exception:
                        pass

        # Prune old cached screenshots (keep newest 10)
        try:
            files = sorted(
                (os.path.join(CACHE_SCREEN, f) for f in os.listdir(CACHE_SCREEN)),
                key=os.path.getmtime,
                reverse=True,
            )
            for old in files[10:]:
                try:
                    os.unlink(old)
                except Exception:
                    pass
        except Exception:
            pass

        wins = self.list_windows()
        active_win = next((w for w in wins if w.get("active")), None)
        return {
            "ok": True,
            "path": final_path,
            "image_width": out_w,
            "image_height": out_h,
            "screen_width": sw,
            "screen_height": sh,
            "active_window": active_win,
        }

    # --- Input Execution (RemoteDesktop Portal -> ydotool -> wtype/xdotool) ---
    def _input_move(self, x_px: float, y_px: float) -> tuple[bool, str]:
        self._last_xy = (x_px, y_px)
        if self.portal.ensure_connected():
            self.portal.move_abs(x_px, y_px)
            return True, "portal"
        if has_bin("ydotool"):
            r = subprocess.run(["ydotool", "mousemove", "--absolute", "-x", str(int(x_px)), "-y", str(int(y_px))],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
            if r.returncode == 0:
                return True, "ydotool"
        if has_bin("xdotool"):
            r = subprocess.run(["xdotool", "mousemove", str(int(x_px)), str(int(y_px))],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
            if r.returncode == 0:
                return True, "xdotool"
        return False, self.portal.last_error or "RemoteDesktop portal declined and neither ydotool nor xdotool is installed."

    def _input_nudge(self, dx: float, dy: float) -> tuple[bool, str]:
        if self.portal.ensure_connected():
            self.portal.move_rel(dx, dy)
            return True, "portal"
        if has_bin("ydotool"):
            r = subprocess.run(["ydotool", "mousemove", "--", str(int(round(dx))), str(int(round(dy)))],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
            if r.returncode == 0:
                return True, "ydotool"
        if has_bin("xdotool"):
            r = subprocess.run(["xdotool", "mousemove_relative", "--", str(int(round(dx))), str(int(round(dy)))],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
            if r.returncode == 0:
                return True, "xdotool"
        return False, self.portal.last_error or "Relative mouse movement unavailable."

    def _input_mouse_state(self, button: str, down: bool, x_px: float | None = None, y_px: float | None = None) -> tuple[bool, str]:
        btn = (button or "left").strip().lower()
        p_btn, x_btn, ydo_down, ydo_up, _ = BTN_MAP.get(btn, BTN_MAP["left"])
        if x_px is not None and y_px is not None:
            self._input_move(x_px, y_px)
        if down:
            self._held_buttons.add(btn)
        else:
            self._held_buttons.discard(btn)
        if self.portal.ensure_connected():
            self.portal.button_state(p_btn, down)
            return True, "portal"
        if has_bin("ydotool"):
            r = subprocess.run(["ydotool", "click", ydo_down if down else ydo_up],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
            if r.returncode == 0:
                return True, "ydotool"
        if has_bin("xdotool"):
            r = subprocess.run(["xdotool", "mousedown" if down else "mouseup", x_btn],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
            if r.returncode == 0:
                return True, "xdotool"
        return False, self.portal.last_error or "Mouse button state unavailable."

    def _input_key_state(self, combo: str, down: bool) -> tuple[bool, str]:
        if not combo:
            return True, "noop"
        if down:
            self._held_keys.add(combo)
        else:
            self._held_keys.discard(combo)
        if self.portal.ensure_connected():
            self.portal.key_state(combo, down)
            return True, "portal"
        if has_bin("xdotool"):
            xcombo = to_xdotool_combo(combo)
            r = subprocess.run(["xdotool", "keydown" if down else "keyup", xcombo],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
            if r.returncode == 0:
                return True, "xdotool"
        if has_bin("wtype"):
            parts = split_combo(combo)
            args = ["wtype"]
            for p in parts:
                low = p.lower()
                if low in WTYPE_MODS:
                    args += ["-M" if down else "-m", WTYPE_MODS[low]]
                elif down:
                    args += ["-P", p]
                else:
                    args += ["-p", p]
            if len(args) > 1:
                r = subprocess.run(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
                if r.returncode == 0:
                    return True, "wtype"
        return False, self.portal.last_error or "Key state unavailable."

    def release_all(self):
        for btn in list(self._held_buttons):
            try:
                self._input_mouse_state(btn, False)
            except Exception:
                pass
        for key in list(self._held_keys):
            try:
                self._input_key_state(key, False)
            except Exception:
                pass
        self._held_buttons.clear()
        self._held_keys.clear()

    def _input_click(self, x_px: float, y_px: float, kind: str, hold_ms: int = 25) -> tuple[bool, str]:
        self._last_xy = (x_px, y_px)
        if self.portal.ensure_connected():
            self.portal.move_abs(x_px, y_px)
            time.sleep(0.015)
            if kind == "right_click":
                self.portal.click_button(BTN_RIGHT, 1, hold_ms)
            elif kind == "middle_click":
                self.portal.click_button(BTN_MIDDLE, 1, hold_ms)
            elif kind == "double_click":
                self.portal.click_button(BTN_LEFT, 2, hold_ms)
            else:
                self.portal.click_button(BTN_LEFT, 1, hold_ms)
            return True, "portal"
        if has_bin("ydotool"):
            r1 = subprocess.run(["ydotool", "mousemove", "--absolute", "-x", str(int(x_px)), "-y", str(int(y_px))],
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
            code = "0xC1" if kind == "right_click" else ("0xC2" if kind == "middle_click" else "0xC0")
            r2 = subprocess.run(["ydotool", "click", code], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
            if kind == "double_click":
                subprocess.run(["ydotool", "click", code], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
            if r1.returncode == 0 and r2.returncode == 0:
                return True, "ydotool"
        if has_bin("xdotool"):
            r1 = subprocess.run(["xdotool", "mousemove", str(int(x_px)), str(int(y_px))], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
            btn = "3" if kind == "right_click" else ("2" if kind == "middle_click" else "1")
            args = ["xdotool", "click"] + (["--repeat", "2", "1"] if kind == "double_click" else [btn])
            r2 = subprocess.run(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0)
            if r1.returncode == 0 and r2.returncode == 0:
                return True, "xdotool"
        return False, self.portal.last_error or "Pointer control unavailable (approve Remote Desktop permission or install ydotool/xdotool)."

    def _input_drag(self, x1: float, y1: float, x2: float, y2: float) -> tuple[bool, str]:
        self._last_xy = (x2, y2)
        if self.portal.ensure_connected():
            self.portal.move_abs(x1, y1)
            time.sleep(0.025)
            self.portal.button_state(BTN_LEFT, True)
            try:
                steps = 12
                for i in range(1, steps + 1):
                    k = i / float(steps)
                    self.portal.move_abs(x1 + (x2 - x1) * k, y1 + (y2 - y1) * k)
                    time.sleep(0.012)
            finally:
                self.portal.button_state(BTN_LEFT, False)
            return True, "portal"
        if has_bin("xdotool"):
            r = subprocess.run(
                ["xdotool", "mousemove", str(int(x1)), str(int(y1)), "mousedown", "1", "mousemove", str(int(x2)), str(int(y2)), "mouseup", "1"],
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=3.0,
            )
            if r.returncode == 0:
                return True, "xdotool"
        return False, self.portal.last_error or "Drag unavailable."

    def _input_type(self, text: str) -> tuple[bool, str]:
        if not text:
            return True, "noop"
        if self.portal.ensure_connected():
            self.portal.type_text(text)
            return True, "portal"
        if has_bin("wtype"):
            if subprocess.run(["wtype", "--", text], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=3.0).returncode == 0:
                return True, "wtype"
        if has_bin("ydotool"):
            if subprocess.run(["ydotool", "type", "--", text], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=3.0).returncode == 0:
                return True, "ydotool"
        if has_bin("xdotool"):
            if subprocess.run(["xdotool", "type", "--clearmodifiers", "--", text], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=3.0).returncode == 0:
                return True, "xdotool"
        return False, self.portal.last_error or "Typing unavailable."

    def _input_key(self, combo: str, hold_ms: int = 12) -> tuple[bool, str]:
        if not combo:
            return True, "noop"
        if self.portal.ensure_connected():
            self.portal.key_combo(combo, hold_ms)
            return True, "portal"
        if has_bin("wtype"):
            parts = split_combo(combo)
            mods = [WTYPE_MODS[p.lower()] for p in parts[:-1] if p.lower() in WTYPE_MODS]
            key = parts[-1] if parts else ""
            if key:
                args = ["wtype"]
                for m in mods:
                    args += ["-M", m]
                args += ["-k", key]
                for m in reversed(mods):
                    args += ["-m", m]
                if subprocess.run(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0).returncode == 0:
                    return True, "wtype"
        if has_bin("xdotool"):
            xcombo = to_xdotool_combo(combo)
            if subprocess.run(["xdotool", "key", xcombo], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0).returncode == 0:
                return True, "xdotool"
        return False, self.portal.last_error or "Key combo unavailable."

    def _input_scroll(self, dy: int, dx: int = 0) -> tuple[bool, str]:
        if self.portal.ensure_connected():
            self.portal.scroll(dy, dx)
            return True, "portal"
        clicks = max(1, min(20, abs(dy) // 100 or 1))
        if has_bin("ydotool"):
            ydo_dy = -clicks if dy < 0 else clicks
            if subprocess.run(["ydotool", "mousemove", "-w", "--", "0", str(ydo_dy)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0).returncode == 0:
                return True, "ydotool"
        if has_bin("xdotool"):
            btn = "5" if dy < 0 else "4"
            if subprocess.run(["xdotool", "click", "--repeat", str(clicks), btn], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0).returncode == 0:
                return True, "xdotool"
        return False, self.portal.last_error or "Scroll unavailable."

    # --- Open App & Browser Super-Actions ---
    def open_app(self, app_name: str) -> dict:
        clean = app_name.strip()
        if not clean:
            return {"ok": False, "error": "Missing app name"}
        self._invalidate_windows()
        focused = self.window_action(clean, "focus")
        if focused.get("ok"):
            focused["already_open"] = True
            return focused

        low = clean.lower()
        aliases = {
            "chrome": ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"],
            "google chrome": ["google-chrome", "google-chrome-stable", "chromium"],
            "firefox": ["firefox", "org.mozilla.firefox"],
            "brave": ["brave-browser", "brave"],
            "terminal": ["konsole", "gnome-terminal", "kitty", "alacritty", "wezterm"],
            "files": ["dolphin", "nautilus", "thunar"],
            "code": ["code", "codium"],
            "vscode": ["code", "codium"],
            "settings": ["systemsettings", "gnome-control-center"],
        }
        candidates = aliases.get(low, [low, clean])
        for cand in candidates:
            if has_bin(cand):
                subprocess.Popen([cand], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
                return {"ok": True, "launched": cand}
            if has_bin("gtk-launch"):
                desk = cand if cand.endswith(".desktop") else f"{cand}.desktop"
                try:
                    if subprocess.run(["gtk-launch", desk], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.5).returncode == 0:
                        return {"ok": True, "launched": desk}
                except Exception:
                    pass
        if has_bin("xdg-open"):
            subprocess.Popen(["xdg-open", clean], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
            return {"ok": True, "launched": clean}
        return {"ok": False, "error": f"Could not launch '{clean}'"}

    def browser_action(self, req: dict) -> dict:
        op = str(req.get("browser_action") or req.get("op") or "open_url").lower()
        browser_name = str(req.get("browser") or req.get("app") or "").strip()
        if op == "history":
            if browser_name and browser_name.lower() != "firefox":
                return {"ok": False, "error": "Browser history currently supports Firefox on Linux."}
            browser_name = "firefox"
        url = str(req.get("url") or "").strip()
        text = str(req.get("text") or "").strip()

        target_browsers = [browser_name] if browser_name else ["firefox", "chrome", "chromium", "brave", "edge"]
        focused = None
        for b in target_browsers:
            if not b:
                continue
            r = self.window_action(b, "focus")
            if r.get("ok"):
                focused = r
                break

        if op == "open_url":
            if not url:
                return {"ok": False, "error": "Missing url"}
            if any(ch.isspace() for ch in url):
                return {"ok": False, "error": "Invalid URL containing whitespace"}
            if not re.match(r"^[a-zA-Z][a-zA-Z0-9+.-]*://", url):
                url = "https://" + url
            if not (url.lower().startswith("http://") or url.lower().startswith("https://")):
                return {"ok": False, "error": "Only http:// and https:// URLs are allowed"}
            allowed_browsers = {
                "firefox", "google-chrome", "google-chrome-stable", "chromium",
                "chromium-browser", "brave", "brave-browser", "microsoft-edge", "vivaldi",
            }
            b_low = browser_name.lower()
            if b_low in allowed_browsers and has_bin(b_low):
                subprocess.Popen([b_low, url], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
                return {"ok": True, "browser": b_low, "url": url}
            subprocess.Popen(["xdg-open", url], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
            return {"ok": True, "url": url}

        if op == "list_tabs":
            try:
                with urllib.request.urlopen("http://127.0.0.1:9222/json/list", timeout=0.6) as resp:
                    tabs = json.loads(resp.read().decode("utf-8"))
                    return {"ok": True, "source": "cdp", "tabs": [{"title": t.get("title"), "url": t.get("url"), "id": t.get("id")} for t in tabs if t.get("type") == "page"]}
            except Exception:
                ui = self.read_ui(browser_name or "firefox", max_items=60)
                tabs = [e for e in ui.get("elements", []) if e.get("role") == "page tab"]
                return {"ok": True, "source": "at-spi", "tabs": tabs}

        if not focused:
            launched = self.open_app(browser_name or "firefox")
            if not launched.get("ok"):
                return launched
            time.sleep(0.6)

        if op == "history":
            if not focused:
                focused = self.window_action("firefox", "focus")
                if not focused.get("ok"):
                    return focused
            ok, via = self._input_key("ctrl+h")
            return {"ok": ok, "browser_action": op, "via": via}

        key_map = {
            "new_tab": "ctrl+t",
            "close_tab": "ctrl+w",
            "next_tab": "ctrl+tab",
            "prev_tab": "ctrl+shift+tab",
            "back": "alt+left",
            "forward": "alt+right",
            "refresh": "ctrl+r",
            "reload": "ctrl+r",
            "zoom_in": "ctrl+plus",
            "zoom_out": "ctrl+minus",
            "devtools": "ctrl+shift+i",
        }
        if op in key_map:
            ok, why = self._input_key(key_map[op])
            return {"ok": ok, "browser_action": op, "via": why}
        if op in ("address_bar", "navigate"):
            ok, why = self._input_key("ctrl+l")
            if not ok:
                return {"ok": False, "error": why}
            if url:
                time.sleep(0.05)
                self._input_type(url)
                time.sleep(0.04)
                self._input_key("return")
            return {"ok": True, "browser_action": op, "url": url}
        if op == "find":
            ok, why = self._input_key("ctrl+f")
            if not ok:
                return {"ok": False, "error": why}
            if text:
                time.sleep(0.05)
                self._input_type(text)
                time.sleep(0.04)
                self._input_key("return")
            return {"ok": True, "browser_action": op, "query": text}
        if op == "scroll_down":
            ok, why = self._input_scroll(-420)
            return {"ok": ok, "via": why}
        if op == "scroll_up":
            ok, why = self._input_scroll(420)
            return {"ok": ok, "via": why}
        return {"ok": False, "error": f"Unknown browser_action: {op}"}

    def inspect_state(self, max_ui: int = 16) -> dict:
        wins = self.list_windows()
        active = next((w for w in wins if w.get("active")), None)
        sw, sh = self._refresh_screen_size()
        compact_wins = [
            {
                "app": w.get("app", ""),
                "title": (w.get("title") or "")[:70],
                "active": bool(w.get("active")),
                "x": w.get("x", 0),
                "y": w.get("y", 0),
                "w": w.get("width", w.get("w", 0)),
                "h": w.get("height", w.get("h", 0)),
            }
            for w in wins[:18]
        ]
        ui_elements = []
        active_app = (active or {}).get("app", "")
        if active_app and max_ui > 0:
            ui = self.read_ui(active_app, max_items=max_ui)
            if ui.get("ok"):
                ui_elements = ui.get("elements", [])[:max_ui]
        return {
            "ok": True,
            "screen_width": sw,
            "screen_height": sh,
            "active_window": active,
            "windows": compact_wins,
            "ui_elements": ui_elements,
        }

    def handle(self, req: dict) -> dict:
        action = str(req.get("action") or req.get("op") or "").strip().lower()
        if action == "screen":
            sw, sh = self._refresh_screen_size()
            return {"ok": True, "x": 0, "y": 0, "w": sw, "h": sh}

        if action == "release_all":
            self.release_all()
            return {"ok": True}

        if action in ("inspect_state", "state", "desktop_state"):
            return self.inspect_state(max(0, min(120, int(req.get("max_items", 16)))))

        if action == "scene":
            return self.scene()

        if action == "has_app":
            return {"ok": self.has_app(str(req.get("app") or ""))}

        if action == "mouse":
            if not is_wayland() and has_bin("xdotool"):
                try:
                    out = subprocess.run(["xdotool", "getmouselocation", "--shell"], capture_output=True, text=True, timeout=1.0).stdout
                    at = dict(line.split("=", 1) for line in out.splitlines() if "=" in line)
                    if "X" in at and "Y" in at:
                        return {"ok": True, "x": int(at["X"]), "y": int(at["Y"])}
                except Exception:
                    pass
            return {"ok": False}

        if action in ("click", "double_click", "right_click", "middle_click", "drag", "type", "key", "scroll", "mouse_down", "key_down"):
            self._make_ready()

        if action in ("pill", "callout", "highlight", "point", "hide_overlay"):
            return {"ok": True, "shown": action}

        if action in ("list_windows", "list_apps"):
            wins = self.list_windows(force=True)
            sw, sh = self._refresh_screen_size()
            if action == "list_apps":
                apps = sorted({(f"{w['app']}: {w['title']}" if w.get("app") and w.get("title") else (w.get("title") or w.get("app") or "")) for w in wins if w.get("title") or w.get("app")})
                return {"ok": True, "apps": apps, "windows": wins}
            return {"ok": True, "windows": wins, "screen_width": sw, "screen_height": sh}

        if action == "focus_window":
            return self.window_action(str(req.get("app") or req.get("title") or req.get("text") or ""), "focus")

        if action == "window_action":
            return self.window_action(
                str(req.get("app") or req.get("title") or ""),
                str(req.get("window_op") or req.get("op") or "focus"),
                req.get("bounds") if isinstance(req.get("bounds"), dict) else None,
            )

        if action in ("read_ui", "read_screen"):
            return self.read_ui(str(req.get("app") or ""), max(1, min(120, int(req.get("max_items", 40)))))

        if action == "click_text":
            needle = str(req.get("text") or "").strip().lower()
            if not needle:
                return {"ok": False, "error": "Missing text to click"}
            ui = self.read_ui(str(req.get("app") or ""), max_items=120)
            for el in ui.get("elements", []):
                if needle in el.get("name", "").lower() or needle in el.get("text", "").lower():
                    ok, via = self._input_click(el["cx"], el["cy"], "click")
                    return {"ok": ok, "clicked": el, "via": via, "x": el["cx"], "y": el["cy"]}
            return {"ok": False, "error": f"Could not find UI element containing '{needle}'"}

        if action == "screenshot":
            return self.screenshot(int(req.get("max_width") or 1280))

        if action == "open_app":
            return self.open_app(str(req.get("app") or ""))

        if action == "open_url":
            return self.browser_action({"browser_action": "open_url", "url": req.get("url", ""), "browser": req.get("app", "")})

        if action == "browser":
            return self.browser_action(req)

        if action == "move":
            x, y = self._resolve_xy(req.get("x"), req.get("y"))
            ok, via = self._input_move(x, y)
            return {"ok": ok, "x": round(x), "y": round(y), "via": via} if ok else {"ok": False, "error": via}

        if action == "nudge":
            dx = float(req.get("dx") or 0.0)
            dy = float(req.get("dy") or 0.0)
            if dx != dx or dy != dy:
                return {"ok": False, "error": "Invalid delta"}
            ok, via = self._input_nudge(dx, dy)
            return {"ok": ok, "via": via} if ok else {"ok": False, "error": via}

        if action in ("mouse_down", "mouse_up"):
            x_px = y_px = None
            if req.get("x") is not None and req.get("y") is not None:
                x_px, y_px = self._resolve_xy(req.get("x"), req.get("y"))
            ok, via = self._input_mouse_state(str(req.get("button") or "left"), action == "mouse_down", x_px, y_px)
            return {"ok": ok, "via": via} if ok else {"ok": False, "error": via}

        if action in ("key_down", "key_up"):
            ok, via = self._input_key_state(str(req.get("combo") or req.get("text") or ""), action == "key_down")
            return {"ok": ok, "via": via} if ok else {"ok": False, "error": via}

        if action in ("click", "double_click", "right_click", "middle_click"):
            x, y = self._resolve_xy(req.get("x"), req.get("y"))
            hold_ms = int(req.get("ms") or 25)
            ok, via = self._input_click(x, y, action, hold_ms)
            return {"ok": ok, "x": round(x), "y": round(y), "via": via} if ok else {"ok": False, "error": via}

        if action == "drag":
            x1, y1 = self._resolve_xy(req.get("x"), req.get("y"))
            x2, y2 = self._resolve_xy(req.get("to_x"), req.get("to_y"))
            ok, via = self._input_drag(x1, y1, x2, y2)
            return {"ok": ok, "from": [round(x1), round(y1)], "to": [round(x2), round(y2)], "via": via} if ok else {"ok": False, "error": via}

        if action == "type":
            ok, via = self._input_type(str(req.get("text") or ""))
            return {"ok": ok, "via": via} if ok else {"ok": False, "error": via}

        if action == "key":
            hold_ms = int(req.get("ms") or 12)
            ok, via = self._input_key(str(req.get("combo") or req.get("text") or ""), hold_ms)
            return {"ok": ok, "via": via} if ok else {"ok": False, "error": via}

        if action == "scroll":
            dy = int(req.get("dy") if req.get("dy") is not None else -300)
            dx = int(req.get("dx") or 0)
            if req.get("x") is not None and req.get("y") is not None:
                x, y = self._resolve_xy(req.get("x"), req.get("y"))
                self._input_move(x, y)
            ok, via = self._input_scroll(dy, dx)
            return {"ok": ok, "via": via} if ok else {"ok": False, "error": via}

        if action == "clipboard_get":
            for cmd in (["wl-paste", "--no-newline"], ["xclip", "-o", "-selection", "clipboard"], ["xsel", "-ob"]):
                if has_bin(cmd[0]):
                    try:
                        out = subprocess.check_output(cmd, stderr=subprocess.DEVNULL, text=True, timeout=1.5)
                        return {"ok": True, "text": out[:8000]}
                    except Exception:
                        pass
            return {"ok": False, "error": "Clipboard read unavailable"}

        if action == "clipboard_set":
            txt = str(req.get("text") or "")
            for cmd in (["wl-copy"], ["xclip", "-i", "-selection", "clipboard"], ["xsel", "-ib"]):
                if has_bin(cmd[0]):
                    try:
                        subprocess.run(cmd, input=txt.encode("utf-8"), check=True, timeout=1.5)
                        return {"ok": True}
                    except Exception:
                        pass
            return {"ok": False, "error": "Clipboard write unavailable"}

        if action == "wait":
            ms = max(10, min(10000, int(req.get("ms") or 300)))
            time.sleep(ms / 1000.0)
            return {"ok": True, "waited_ms": ms}

        return {"ok": False, "error": f"Unknown Linux computer_use action: {action}"}


def main():
    try:
        signal.signal(signal.SIGCHLD, signal.SIG_IGN)
    except Exception:
        pass
    cu = LinuxComputerUse()
    atexit.register(cu.release_all)

    def _on_term(_signum, _frame):
        cu.release_all()
        sys.exit(0)

    for sig_name in ("SIGTERM", "SIGINT"):
        sig = getattr(signal, sig_name, None)
        if sig is not None:
            try:
                signal.signal(sig, _on_term)
            except Exception:
                pass

    try:
        for raw in sys.stdin:
            line = raw.strip()
            if not line:
                continue
            try:
                req = json.loads(line)
                if not isinstance(req, dict):
                    res = {"ok": False, "error": "Request must be a JSON object"}
                else:
                    res = cu.handle(req)
            except Exception as e:
                if "DBus" in type(e).__name__ or "org.freedesktop" in str(e):
                    cu.portal.session = None
                res = {"ok": False, "error": str(e)}
            try:
                sys.stdout.write(json.dumps(res) + "\n")
                sys.stdout.flush()
            except BrokenPipeError:
                break
    finally:
        cu.release_all()


if __name__ == "__main__":
    main()
