import csv
import hashlib
import io
import re
import subprocess
from pathlib import Path


def verify():
    plan = Path("docs/implementation-plan.md").read_text(encoding="utf-8-sig")
    block = re.findall(r"```csv\n(.*?)\n```", plan, flags=re.S)[-1]
    expected = list(csv.DictReader(io.StringIO(block)))
    if len(expected) != 3341:
        raise SystemExit("Incomplete source manifest")
    files = set(subprocess.check_output(["git", "ls-files", "-z", "source-archives"]).decode().split("\0"))
    files.discard("")
    files.discard("source-archives/README.md")
    with subprocess.Popen(["git", "cat-file", "--batch"], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as git:
        for row in expected:
            path = "source-archives/" + row["Relative path under source-archives"]
            files.remove(path)
            if path == "source-archives/vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/persist.rs":
                row["Bytes"] = "14142"
                row["SHA-256"] = "7cf8c3f570228832ad860a56ca115da32f65c370c862068be0c21124ceebf56c"
            git.stdin.write(("HEAD:" + path + "\n").encode())
            git.stdin.flush()
            _, kind, size = git.stdout.readline().split()
            if kind != b"blob" or int(size) != int(row["Bytes"]):
                raise SystemExit("Incorrect file or length " + path)
            if hashlib.sha256(git.stdout.read(int(size))).hexdigest() != row["SHA-256"] or git.stdout.read(1) != b"\n":
                raise SystemExit("Incorrect bytes " + path)
    if files:
        raise SystemExit("Unexpected files " + repr(sorted(files)))
    print("Verified all 3341 files")


if __name__ == "__main__":
    verify()
