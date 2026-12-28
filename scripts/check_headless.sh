#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ -n "${VOUY_BIN:-}" ]]; then
    vouy_bin="$VOUY_BIN"
else
    (cd "$repo_root" && zig build -Doptimize=ReleaseFast)
    vouy_bin="$repo_root/zig-out/bin/vouy"
fi

if [[ ! -x "$vouy_bin" ]]; then
    printf 'check_headless: executable not found: %s\n' "$vouy_bin" >&2
    exit 1
fi

python3 - "$vouy_bin" <<'PY'
import json
import os
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

vouy = sys.argv[1]


class MockProvider(BaseHTTPRequestHandler):
    requests = []
    request_statuses = []
    status = 200
    status_sequence = []

    def log_message(self, *_args):
        pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length", 0)))
        request = json.loads(body)
        MockProvider.requests.append(request)
        status = MockProvider.status_sequence.pop(0) if MockProvider.status_sequence else MockProvider.status
        MockProvider.request_statuses.append(status)
        if status != 200:
            payload = json.dumps({"error": {"message": "mock provider failure"}}).encode()
            self.send_response(status)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
            return

        chunks = (
            {
                "id": "headless-check",
                "object": "chat.completion.chunk",
                "model": "mock",
                "choices": [
                    {"index": 0, "delta": {"role": "assistant", "content": "mock answer"}, "finish_reason": None}
                ],
            },
            {
                "id": "headless-check",
                "object": "chat.completion.chunk",
                "model": "mock",
                "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
            },
        )
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        for chunk in chunks:
            self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
        self.wfile.write(b"data: [DONE]\n\n")


server = HTTPServer(("127.0.0.1", 0), MockProvider)
thread = threading.Thread(target=server.serve_forever, daemon=True)
thread.start()

try:
    with tempfile.TemporaryDirectory(prefix="vouy-headless-") as temp:
        home = Path(temp) / "home"
        work = Path(temp) / "work"
        (home / ".vouy").mkdir(parents=True)
        work.mkdir()
        settings = {
            "provider": "bench",
            "model": "bench/mock",
            "providers": {
                "bench": {
                    "protocol": "openai-chat-completions",
                    "base_url": f"http://127.0.0.1:{server.server_port}/v1",
                    "auth": {"type": "none"},
                    "fetch_models": False,
                    "model_defaults": {
                        "context_window": 200000,
                        "supports_tool_use": True,
                        "reasoning_efforts": {
                            "low": {"reasoning_effort": "low"},
                            "medium": {"reasoning_effort": "medium"},
                            "high": {"reasoning_effort": "high"},
                        },
                    },
                }
            },
        }
        (home / ".vouy" / "settings.json").write_text(json.dumps(settings))
        env = dict(os.environ, HOME=str(home), VOUY_OFFLINE="1")
        command = [
            vouy,
            "ask",
            "--quiet",
            "--no-color",
            "--effort",
            "low",
            "--ask",
            "--no-save",
            "--provider",
            "bench",
            "--model",
            "mock",
            "--",
            "pwd",
        ]

        success = subprocess.run(command, cwd=work, env=env, capture_output=True, timeout=60)
        if success.returncode != 0:
            raise SystemExit(
                "mock success failed:\n"
                + success.stdout.decode("utf-8", "replace")
                + success.stderr.decode("utf-8", "replace")
            )
        output = success.stdout.decode("utf-8", "replace")
        errors = success.stderr.decode("utf-8", "replace")
        if output != "mock answer":
            raise SystemExit(f"expected streamed plain text, got {output!r}")
        if "\x1b" in output or "\x1b" in errors:
            raise SystemExit("headless output contains ANSI escape sequences")
        if errors:
            raise SystemExit(f"successful headless ask wrote stderr: {errors!r}")
        if not MockProvider.requests:
            raise SystemExit("mock provider received no request")
        request_text = json.dumps(MockProvider.requests[-1])
        if str(work.resolve()) not in request_text:
            raise SystemExit("mock request did not contain the caller's working directory")
        print("headless success: streamed plain text; caller cwd present in request")

        MockProvider.requests = []
        MockProvider.request_statuses = []
        MockProvider.status_sequence = [500, 501]
        failure = subprocess.run(command, cwd=work, env=env, capture_output=True, timeout=60)
        failure_errors = failure.stderr.decode("utf-8", "replace")
        if failure.returncode == 0:
            raise SystemExit("HTTP 500 unexpectedly succeeded")
        if failure_errors.count("\n") != 1 or not failure_errors.startswith("vouy: "):
            raise SystemExit(f"expected one `vouy:` error line, got {failure_errors!r}")
        if "\x1b" in failure_errors:
            raise SystemExit("headless error contains ANSI escape sequences")
        if 500 not in MockProvider.request_statuses:
            raise SystemExit("local mock did not return HTTP 500")
        print("headless HTTP 500: nonzero exit; one `vouy:` stderr line")

        remote_settings = json.loads((home / ".vouy" / "settings.json").read_text())
        remote_settings["providers"] = {
            "remote": {
                **settings["providers"]["bench"],
                "base_url": "https://models.example.invalid/v1",
            }
        }
        (home / ".vouy" / "settings.json").write_text(json.dumps(remote_settings))
        remote_command = list(command)
        remote_command[remote_command.index("--provider") + 1] = "remote"
        MockProvider.requests = []
        MockProvider.request_statuses = []
        remote = subprocess.run(remote_command, cwd=work, env=env, capture_output=True, timeout=60)
        expected = "vouy: offline mode allows only local models (Ollama, llama.cpp)\n"
        remote_errors = remote.stderr.decode("utf-8", "replace")
        if remote.returncode == 0 or remote_errors != expected or remote.stdout:
            raise SystemExit(f"remote provider was not rejected before connecting: {remote!r}")
        if MockProvider.requests:
            raise SystemExit("offline remote rejection contacted the local mock")
        print("headless offline remote selection: rejected before connecting with exact one-line error")
finally:
    server.shutdown()
    server.server_close()
    thread.join(timeout=5)
PY
