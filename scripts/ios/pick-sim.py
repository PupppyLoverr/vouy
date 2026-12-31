import json
import subprocess
import sys


def simctl(*args):
    return subprocess.run(["xcrun", "simctl", *args], capture_output=True, text=True, check=True).stdout


def version(runtime):
    return tuple(int(p) for p in runtime.rsplit("iOS-", 1)[-1].split("-") if p.isdigit()) if "iOS-" in runtime else ()


found = json.loads(simctl("list", "devices", "available", "-j"))
if "ipad" in sys.argv[1:]:
    pads = [(version(r), "Pro 11" in d["name"] or "Pro (11" in d["name"], d["udid"]) for r, ds in found["devices"].items() for d in ds if d["name"].startswith("iPad")]
    print(max(pads)[2])
    sys.exit()
phones = []
for runtime, devices in found["devices"].items():
    for d in devices:
        if d["name"].startswith("iPhone"):
            phones.append((version(runtime), runtime, d["name"], d["udid"]))
newest = max(v for v, _, _, _ in phones)
runtime = next(r for v, r, _, _ in phones if v == newest)
if not any(n == "iPhone 16e" and v == newest for v, _, n, _ in phones):
    kinds = json.loads(simctl("list", "devicetypes", "-j"))["devicetypes"]
    kind = next((k["identifier"] for k in kinds if k["name"] == "iPhone 16e"), None)
    if kind:
        try:
            udid = simctl("create", "iPhone 16e", kind, runtime).strip()
            phones.append((newest, runtime, "iPhone 16e", udid))
        except subprocess.CalledProcessError:
            pass
want = ["iPhone 16e", "iPhone 17", "iPhone 16", "iPhone 15", "iPhone 14"]
best = sorted((want.index(n) if n in want else 99, n, u) for v, _, n, u in phones if v == newest)
print(best[0][2])
