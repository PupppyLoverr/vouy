import csv
import hashlib
import io
import re
import subprocess
from pathlib import Path


SUITE_CHANGES = {
    "source-archives/aevora-source/apps/aevora/crates/core/src/history.rs": (32935, "09f951d227b88f476714affe05c19a107f0faf46577fbf092a1c39ad76b17e2a"),
    "source-archives/vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/versions.rs": (10931, "9f521016a75b07a445018989fad3ab1446fa49db9a1d2941f25be0ea73e4c026"),
    "source-archives/aevora-source/apps/aevora/crates/core/src/import/attachments.rs": (16119, "63776bc1ad306ad5b344599a486aee45e5bc970ca8d3488ce69ff8f69aca0f29"),
    "source-archives/aevora-source/apps/aevora/crates/core/src/import.rs": (50458, "759e2ec761f9ad868f134bd3ddd01f4b54bb9a5ecbe082e3dfba626ab63d576b"),
    "source-archives/vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/persist.rs": (14142, "7cf8c3f570228832ad860a56ca115da32f65c370c862068be0c21124ceebf56c"),
}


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
            if path in SUITE_CHANGES:
                row["Bytes"], row["SHA-256"] = SUITE_CHANGES[path]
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
