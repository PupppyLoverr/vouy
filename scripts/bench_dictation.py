#!/usr/bin/env python3
"""Measure first-partial latency and real-time factor for both pinned Sherpa ASR packs."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import tarfile
import tempfile
import urllib.request

RELEASES = "https://github.com/k2-fsa/sherpa-onnx/releases/download/"
PACKS = {
    "nemotron-3.5-160ms": {
        "url": "asr-models/sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-160ms-int8-2026-06-11.tar.bz2",
        "sha256": "a81909a1780d84cff16d73c15e13e67d9d81d8839faf14870d507d8499f7a61a",
        "size": 475273363,
    },
    "nemotron-3.5-320ms": {
        "url": "asr-models/sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-320ms-int8-2026-06-11.tar.bz2",
        "sha256": "5f311142337a5c161e92d49f7a3009d8607d3836f39d610bff5307c74d1d2c53",
        "size": 475272949,
    },
}
LIBRARY = {
    "url": "v2.0.4/sherpa-onnx-v2.0.4-osx-universal2-shared-lib.tar.bz2",
    "sha256": "d8d86685fdc42ee5b335d7bf1192b17d07a40bb53171d4dd9422b121befabce5",
    "size": 20618611,
}
VAD = {
    "url": "asr-models/silero_vad.onnx",
    "sha256": "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
    "size": 643854,
}
REQUIRED_MODEL_FILES = ("encoder.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx", "tokens.txt")


def verified(path: Path, spec: dict) -> bool:
    if not path.is_file() or path.stat().st_size != spec["size"]:
        return False
    checksum = hashlib.sha256()
    with path.open("rb") as contents:
        while chunk := contents.read(1024 * 1024):
            checksum.update(chunk)
    digest = checksum.hexdigest()
    return digest == spec["sha256"]


def obtain(spec: dict, cache: Path, supplied: Path | None = None) -> Path:
    cache.mkdir(parents=True, exist_ok=True)
    if supplied is not None and verified(supplied, spec):
        return supplied
    name = Path(spec["url"]).name
    destination = cache / name
    if not verified(destination, spec):
        partial = destination.with_suffix(destination.suffix + ".part")
        print(f"Downloading pinned asset {spec['url']}", flush=True)
        with urllib.request.urlopen(RELEASES + spec["url"], timeout=120) as response, partial.open("wb") as output:
            while chunk := response.read(1024 * 1024):
                output.write(chunk)
        if not verified(partial, spec):
            partial.unlink(missing_ok=True)
            raise RuntimeError(f"pinned asset size or SHA-256 mismatch: {spec['url']}")
        partial.replace(destination)
    return destination


def extract(archive: Path, destination: Path) -> None:
    destination.mkdir(parents=True, exist_ok=True)
    with tarfile.open(archive, "r:bz2") as bundle:
        members = bundle.getmembers()
        root = destination.resolve()
        for member in members:
            name = PurePosixPath(member.name)
            target = (destination / member.name).resolve()
            if name.is_absolute() or ".." in name.parts or (target != root and root not in target.parents):
                raise RuntimeError(f"unsafe path in pinned model archive: {member.name}")
            if not (member.isfile() or member.isdir()):
                raise RuntimeError(f"unsupported entry in pinned model archive: {member.name}")
        for member in members:
            target = destination / member.name
            if member.isdir():
                target.mkdir(parents=True, exist_ok=True)
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            with bundle.extractfile(member) as source, target.open("wb") as output:
                shutil.copyfileobj(source, output)
            target.chmod((member.mode & 0o755) | 0o200)


def find_file(root: Path, name: str) -> Path | None:
    if not root.is_dir():
        return None
    return next(root.rglob(name), None)


def model_directory(root: Path) -> Path | None:
    files = [find_file(root, name) for name in REQUIRED_MODEL_FILES]
    if any(path is None for path in files):
        return None
    return files[0].parent


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--wav", type=Path, default=Path(__file__).resolve().parents[1] / "app/assets/dictation/test.wav")
    parser.add_argument("--models-root", type=Path, default=Path.home() / ".vouy/voice")
    args = parser.parse_args()
    repo = Path(__file__).resolve().parents[1]
    app = repo / "app"
    cache = Path.home() / ".cache/vouy/dictation-bench"
    if not args.wav.is_file():
        raise SystemExit(f"test WAV not found: {args.wav}")

    results = []
    cache.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="dictation-bench-", dir=cache) as temporary:
        work = Path(temporary)
        existing_library = args.models_root / "sherpa-2.0.4"
        library = find_file(existing_library, "libsherpa-onnx-c-api.dylib")
        runtime = find_file(existing_library, "libonnxruntime.dylib")
        if library is None or runtime is None:
            supplied = Path("/tmp/sherpa-osx.tar.bz2")
            library_archive = obtain(LIBRARY, work, supplied if supplied.is_file() else None)
            extracted = work / "sherpa-2.0.4"
            extract(library_archive, extracted)
            if library_archive.parent == work:
                library_archive.unlink(missing_ok=True)
            library = find_file(extracted, "libsherpa-onnx-c-api.dylib")
            runtime = find_file(extracted, "libonnxruntime.dylib")
        if library is None or runtime is None:
            raise RuntimeError("pinned macOS Sherpa archive lacks the required dylibs")

        vad = find_file(args.models_root / "silero-vad", "silero_vad.onnx")
        if vad is None or not verified(vad, VAD):
            vad = work / "silero_vad.onnx"
            if not verified(vad, VAD):
                with urllib.request.urlopen(RELEASES + VAD["url"], timeout=120) as response:
                    vad.write_bytes(response.read())
            if not verified(vad, VAD):
                raise RuntimeError("pinned VAD model size or SHA-256 mismatch")

        for model, spec in PACKS.items():
            hearing = model_directory(args.models_root / model)
            temporary_model = None
            if hearing is None:
                archive = obtain(spec, work)
                temporary_model = work / model
                extract(archive, temporary_model)
                archive.unlink(missing_ok=True)
                hearing = model_directory(temporary_model)
            if hearing is None:
                raise RuntimeError(f"pinned archive contains no usable model: {model}")
            env = dict(os.environ)
            env.update({
                "VOUY_DICTATION_TEST_WAV": str(args.wav.resolve()),
                "VOUY_DICTATION_LIBRARY": str(library),
                "VOUY_DICTATION_RUNTIME": str(runtime),
                "VOUY_DICTATION_HEARING_DIR": str(hearing),
                "VOUY_DICTATION_VAD": str(vad),
                "VOUY_DICTATION_MODEL": model,
            })
            try:
                check = subprocess.run(
                    ["cargo", "test", "benchmark_streaming_dictation_wav", "--", "--ignored", "--nocapture"],
                    cwd=app,
                    env=env,
                    text=True,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.STDOUT,
                )
                print(check.stdout, end="")
                if check.returncode:
                    raise SystemExit(check.returncode)
                marker = next((line.split("=", 1)[1] for line in check.stdout.splitlines() if line.startswith("DICTATION_BENCH_RESULT=")), None)
                if marker is None:
                    raise RuntimeError(f"benchmark did not report metrics for {model}")
                results.append(json.loads(marker))
            finally:
                if temporary_model is not None:
                    shutil.rmtree(temporary_model, ignore_errors=True)

    output = repo / "bench-results/dictation.json"
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps({"fixture": str(args.wav.relative_to(repo)), "models": results}, indent=2) + "\n")
    print(f"Wrote {output}")


if __name__ == "__main__":
    main()
