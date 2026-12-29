"""Run from a clean production candidate, optionally with an unpacked release path."""
import re
import subprocess
import sys
from pathlib import Path


# The official commit the candidate builds on, and the first one of the experiment.
OFFICIAL, EXPERIMENT = "cc62896", "4b02596"


def check_history():
    if subprocess.check_output(["git", "rev-parse", "--is-shallow-repository"]).strip() == b"true":
        print("History check skipped, this is a shallow clone")
        return
    contains = lambda commit: subprocess.run(["git", "merge-base", "--is-ancestor", commit, "HEAD"], stderr=subprocess.DEVNULL).returncode
    if contains(OFFICIAL) != 0:
        raise SystemExit("The candidate does not build on the official commit " + OFFICIAL)
    # Anything but 0 or 1 means that this clone has never seen the experiment.
    if contains(EXPERIMENT) == 0:
        raise SystemExit("Experiment history in the candidate")
    print("Candidate history passed")


def check():
    check_history()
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
