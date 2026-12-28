"""Run from a clean production candidate, optionally with an unpacked release path."""
import re
import subprocess
import sys
from pathlib import Path


def check():
    tracked = subprocess.check_output(["git", "ls-tree", "-rz", "--name-only", "HEAD"]).decode().split("\0")
    blocked = re.compile(r"(^|/)(source-archives|nexi[-_]s2|nexi\.rs|test-model\.bin|nexi-s2\.bin|dream-trial)(/|$)", re.I)
    paths = list(tracked)
    if len(sys.argv) > 1:
        root = Path(sys.argv[1]).resolve(strict=True)
        if not root.is_dir():
            raise SystemExit("Expected an unpacked release directory")
        paths.extend(p.relative_to(root).as_posix() for p in root.rglob("*"))
    bad = [name for name in paths if blocked.search(name)]
    if bad:
        raise SystemExit("Unexpected release inputs " + repr(bad))
    result = subprocess.run(["git", "grep", "-ilE", "nexi[-_ ]?s2|nexi-shadow|mod nexi|crate::nexi", "HEAD", "--", "app/src", "src", "app/Cargo.toml", "app/Cargo.lock"])
    if result.returncode != 1:
        raise SystemExit("Experimental reference or failed repository scan")
    print("Production source and dependency isolation passed")


if __name__ == "__main__":
    check()
