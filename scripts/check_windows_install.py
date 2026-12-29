"""Install, upgrade, start, remove and install Vouy again on a disposable Windows.

    python scripts/check_windows_install.py NEW_SETUP.exe VERSION [OLD_SETUP.exe]
"""
import hashlib
import json
import os
import subprocess
import sys
import time
import winreg
from pathlib import Path

HOME = Path(os.environ["USERPROFILE"]) / ".vouy"
APP = Path(os.environ["LOCALAPPDATA"]) / "Programs" / "Vouy"
KEPT = {"theme": "dark", "note": "kept over an upgrade"}


def listed():
    root = r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, root) as key:
        for i in range(winreg.QueryInfoKey(key)[0]):
            with winreg.OpenKey(key, winreg.EnumKey(key, i)) as entry:
                try:
                    if winreg.QueryValueEx(entry, "DisplayName")[0].startswith("Vouy"):
                        return winreg.QueryValueEx(entry, "DisplayVersion")[0]
                except FileNotFoundError:
                    pass
    return None


def setup(exe):
    subprocess.run([exe, "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"], check=True, timeout=300)
    assert (APP / "Vouy.exe").is_file(), "Vouy.exe is missing"


def engine():
    out = subprocess.run([str(APP / "Vouy.exe"), "--version"], capture_output=True, timeout=60, check=True)
    return out.stdout.decode(errors="replace").strip()


def opens():
    proc = subprocess.Popen([str(APP / "Vouy.exe")])
    time.sleep(12)
    assert proc.poll() is None, f"Vouy ended by itself with {proc.returncode}"
    subprocess.run(["taskkill", "/T", "/F", "/PID", str(proc.pid)], capture_output=True)
    proc.wait(30)


def remove():
    subprocess.run([str(APP / "unins000.exe"), "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"], check=True, timeout=300)
    end = time.monotonic() + 60
    while (APP / "Vouy.exe").exists() and time.monotonic() < end:
        time.sleep(0.5)
    assert not (APP / "Vouy.exe").exists() and listed() is None, "something stayed"


def main():
    new, version, *old = sys.argv[1:]
    mark = HOME / "install-check.json"
    if old:
        setup(old[0])
        print("before:", listed(), engine())
        opens()
        mark.write_text(json.dumps(KEPT), encoding="utf-8")
    before = {p.name for p in HOME.iterdir()} if HOME.exists() else set()
    setup(new)
    assert listed() == version, f"Windows lists {listed()} and not {version}"
    assert version in engine(), engine()
    opens()
    if old:
        assert json.loads(mark.read_text(encoding="utf-8")) == KEPT
        assert before <= {p.name for p in HOME.iterdir()}, "the upgrade lost a file of the profile"
    remove()
    assert HOME.exists(), "removing the app removed the person's data"
    setup(new)
    opens()
    remove()
    print("Installed, opened, upgraded, removed and installed again")
    print(hashlib.sha256(Path(new).read_bytes()).hexdigest(), Path(new).name, Path(new).stat().st_size)


main()
