#!/usr/bin/env python3
import gzip
import io
import os
import sys
import tarfile
import tempfile
from pathlib import Path


def tar_bytes(root: Path) -> bytes:
    raw = io.BytesIO()
    with gzip.GzipFile(fileobj=raw, mode="wb", mtime=0) as compressed:
        with tarfile.open(fileobj=compressed, mode="w") as archive:
            for path in sorted(root.rglob("*")):
                name = "./" + path.relative_to(root).as_posix()
                info = archive.gettarinfo(str(path), name)
                info.uid = info.gid = 0
                info.uname = info.gname = "root"
                info.mtime = 0
                if path.is_file():
                    with path.open("rb") as contents:
                        archive.addfile(info, contents)
                else:
                    archive.addfile(info)
    return raw.getvalue()


def member(output, name: str, data: bytes, mode: str) -> None:
    header = (
        f"{name + '/':<16}"
        f"{0:<12}"
        f"{0:<6}"
        f"{0:<6}"
        f"{mode:<8}"
        f"{len(data):<10}`\n"
    ).encode("ascii")
    if len(header) != 60:
        raise ValueError(f"invalid ar header for {name}")
    output.write(header)
    output.write(data)
    if len(data) & 1:
        output.write(b"\n")


def main() -> None:
    control, root, destination = map(Path, sys.argv[1:])
    with tempfile.TemporaryDirectory(prefix="vouy-deb-") as temp:
        temp_path = Path(temp)
        (temp_path / "control.tar.gz").write_bytes(tar_bytes(control))
        (temp_path / "data.tar.gz").write_bytes(tar_bytes(root))
        destination.parent.mkdir(parents=True, exist_ok=True)
        with destination.open("wb") as output:
            output.write(b"!<arch>\n")
            member(output, "debian-binary", b"2.0\n", "100644")
            member(output, "control.tar.gz", (temp_path / "control.tar.gz").read_bytes(), "100644")
            member(output, "data.tar.gz", (temp_path / "data.tar.gz").read_bytes(), "100644")


if __name__ == "__main__":
    main()
