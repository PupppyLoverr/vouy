"""Install, upgrade, start, remove and install Vouy again on a disposable Windows.

    python scripts/check_windows_install.py NEW_SETUP.exe VERSION vouy-app.exe [OLD_SETUP.exe]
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


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def opens():
    proc = subprocess.Popen([str(APP / "Vouy.exe")])
    time.sleep(12)
    assert proc.poll() is None, f"Vouy ended by itself with {proc.returncode}"
    subprocess.run(["taskkill", "/T", "/F", "/PID", str(proc.pid)], capture_output=True)
    proc.wait(30)


def running():
    out = subprocess.run(["tasklist", "/FI", "IMAGENAME eq Vouy.exe", "/FO", "CSV", "/NH"], capture_output=True, text=True).stdout
    return [line for line in out.splitlines() if "Vouy.exe" in line]


def remove():
    # The silent installer opens the app, so this also removes a running one.
    print("running before the removal:", len(running()))
    subprocess.run([str(APP / "unins000.exe"), "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"], check=True, timeout=300)
    end = time.monotonic() + 60
    # The uninstaller goes on in a copy of itself: the program goes first, then the
    # entry in the list of Windows, and the uninstaller itself last.
    while (APP.exists() or listed()) and time.monotonic() < end:
        time.sleep(0.5)
    assert not (APP / "Vouy.exe").exists(), "Vouy.exe stayed"
    assert not running(), "Vouy still runs"
    assert listed() is None, f"Windows still lists {listed()}"
    left = sorted(p.name for p in APP.rglob("*")) if APP.exists() else []
    assert not left, f"left in the folder: {left}"


def main():
    new, version, built, *old = sys.argv[1:]
    mark = HOME / "install-check.json"
    if old:
        setup(old[0])
        print("before:", listed(), digest(APP / "Vouy.exe"))
        assert digest(APP / "Vouy.exe") != digest(built)
        opens()
        mark.write_text(json.dumps(KEPT), encoding="utf-8")
    before = {p.name for p in HOME.iterdir()} if HOME.exists() else set()
    setup(new)
    assert listed() == version, f"Windows lists {listed()} and not {version}"
    # The program tells the version of its engine only, so compare the file.
    assert digest(APP / "Vouy.exe") == digest(built), "the installed program is another one"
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
    print(digest(new), Path(new).name, Path(new).stat().st_size)


main()
