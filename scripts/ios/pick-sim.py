import json
import subprocess

found = json.loads(subprocess.run(["xcrun", "simctl", "list", "devices", "available", "-j"], capture_output=True, text=True, check=True).stdout)
phones = []
for runtime, devices in found["devices"].items():
    version = tuple(int(p) for p in runtime.rsplit("iOS-", 1)[-1].split("-") if p.isdigit()) if "iOS-" in runtime else ()
    for d in devices:
        if d["name"].startswith("iPhone"):
            phones.append((version, d["name"], d["udid"]))
want = ["iPhone 16e", "iPhone 17", "iPhone 16", "iPhone 15", "iPhone 14"]
newest = max(v for v, _, _ in phones)
best = sorted((want.index(n) if n in want else 99, -len(v), n, u) for v, n, u in phones if v == newest)
print(best[0][3])
