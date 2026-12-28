#!/usr/bin/env python3
"""Exercise ACP streaming, cancellation, and permission requests with a local mock."""
import json
import os
import select
import subprocess
import sys
import tempfile
import threading
import time
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


class MockProvider(BaseHTTPRequestHandler):
    requests = []

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        MockProvider.requests.append(request)
        messages = request["messages"]
        last = messages[-1]
        user_text = " ".join(message.get("content", "") if isinstance(message.get("content"), str) else ""
                             for message in messages if message.get("role") == "user")

        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()

        def send(delta, finish=None):
            chunk = {
                "id": "acp-check",
                "object": "chat.completion.chunk",
                "model": "mock",
                "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
            }
            self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
            self.wfile.flush()

        try:
            if "permission" in user_text.lower() and not any(message.get("role") == "tool" for message in messages):
                send({"tool_calls": [{
                    "index": 0,
                    "id": "call-acp-permission",
                    "type": "function",
                    "function": {
                        "name": "shell",
                        "arguments": json.dumps({"action": "run", "command": "touch permission-ok"}),
                    },
                }]}, "tool_calls")
            elif last.get("role") == "tool":
                send({"content": "permission completed"})
                send({}, "stop")
            elif "slow" in user_text.lower():
                for index in range(80):
                    send({"content": f"slow-{index} "})
                    time.sleep(0.05)
                send({}, "stop")
            else:
                send({"content": "mock "})
                send({"content": "streamed reply"})
                send({}, "stop")
            self.wfile.write(b"data: [DONE]\n\n")
            self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError):
            pass

    def log_message(self, *_):
        pass


@contextmanager
def engine(exe, home, port, workspace):
    env = os.environ.copy()
    env.update(
        HOME=str(home),
        USERPROFILE=str(home),
        VOUY_LOCAL_TITLES="1",
        NO_PROXY="127.0.0.1,localhost",
        no_proxy="127.0.0.1,localhost",
    )
    env.pop("VOUY_HOME", None)
    proc = subprocess.Popen(
        [str(exe), "acp", "--ask", "--offline"],
        cwd=workspace,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        bufsize=0,
    )
    timer = threading.Timer(45, proc.kill)
    timer.start()
    next_id = 1
    stdout_buffer = bytearray()

    def send(payload):
        proc.stdin.write((json.dumps(payload) + "\n").encode())
        proc.stdin.flush()

    def read_message(timeout=20):
        deadline = time.monotonic() + timeout
        while b"\n" not in stdout_buffer:
            remaining = deadline - time.monotonic()
            ready, _, _ = select.select([proc.stdout.fileno()], [], [], max(0.1, remaining))
            if not ready:
                raise RuntimeError(
                    f"Timed out waiting for ACP output; local provider requests={len(MockProvider.requests)}"
                )
            chunk = os.read(proc.stdout.fileno(), 65536)
            if not chunk:
                stderr = proc.stderr.read().decode("utf-8", "replace")
                raise RuntimeError(f"ACP engine exited: {stderr}")
            stdout_buffer.extend(chunk)
        line, _, remainder = stdout_buffer.partition(b"\n")
        stdout_buffer[:] = remainder
        return json.loads(line)

    def call(method, params, on_message=None, timeout=20):
        nonlocal next_id
        request_id = next_id
        next_id += 1
        send({"jsonrpc": "2.0", "id": request_id, "method": method, "params": params})
        events = []
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            message = read_message(max(0.1, deadline - time.monotonic()))
            if message.get("id") == request_id and "method" not in message:
                if "error" in message:
                    raise RuntimeError(f"{method}: {message['error']}")
                return message["result"], events
            if message.get("method") == "session/update":
                events.append(message["params"]["update"])
            if on_message is not None:
                on_message(message)
        raise RuntimeError(f"Timed out waiting for {method}")

    try:
        initialized, _ = call("initialize", {"protocolVersion": 1, "clientCapabilities": {}})
        assert initialized["protocolVersion"] == 1
        yield call, send
    except BaseException:
        if proc.poll() is None:
            proc.kill()
        proc.wait()
        diagnostics = proc.stderr.read()
        if diagnostics:
            print(diagnostics, file=sys.stderr, end="")
        raise
    finally:
        timer.cancel()
        if proc.poll() is None:
            proc.kill()
        proc.wait()


def text_chunks(events):
    return "".join(
        event.get("content", {}).get("text", "")
        for event in events
        if event.get("sessionUpdate") == "agent_message_chunk"
    )


def run(exe):
    with tempfile.TemporaryDirectory(prefix="vouy-acp-check-") as temp, \
            ThreadingHTTPServer(("127.0.0.1", 0), MockProvider) as server:
        root = Path(temp)
        home = root / "home"
        profile = home / ".vouy"
        workspace = root / "workspace"
        profile.mkdir(parents=True)
        workspace.mkdir()
        provider = {
            "protocol": "openai-chat-completions",
            "base_url": f"http://127.0.0.1:{server.server_port}/v1",
            "auth": {"type": "none"},
            "model_metadata": {"mock": {}},
        }
        settings = {
            "providers": {"local": provider},
            "provider": "local",
            "models": {"local": "mock"},
        }
        (profile / "settings.json").write_text(json.dumps(settings), encoding="utf-8")
        threading.Thread(target=server.serve_forever, daemon=True).start()

        with engine(exe, home, server.server_port, workspace) as (call, send):
            created, _ = call("session/new", {"cwd": str(workspace), "mcpServers": []})
            session_id = created["sessionId"]
            _, events = call("session/prompt", {
                "sessionId": session_id,
                "prompt": [{"type": "text", "text": "Stream a short answer"}],
            })
            reply = text_chunks(events)
            assert "mock streamed reply" in reply, reply
            assert sum(event.get("sessionUpdate") == "agent_message_chunk" for event in events) >= 2, events

            cancel_sent = False

            def cancel_on_chunk(message):
                nonlocal cancel_sent
                update = message.get("params", {}).get("update", {})
                if not cancel_sent and update.get("sessionUpdate") == "agent_message_chunk":
                    cancel_sent = True
                    send({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session_id}})

            result, events = call(
                "session/prompt",
                {"sessionId": session_id, "prompt": [{"type": "text", "text": "Give a slow answer"}]},
                on_message=cancel_on_chunk,
                timeout=20,
            )
            assert cancel_sent, "the mock did not stream before cancellation"
            assert result.get("stopReason") == "cancelled", result
            assert text_chunks(events), events

            permission_seen = False

            def allow_permission(message):
                nonlocal permission_seen
                if message.get("method") != "session/request_permission":
                    return
                permission_seen = True
                send({
                    "jsonrpc": "2.0",
                    "id": message["id"],
                    "result": {"outcome": {"outcome": "selected", "optionId": "allow_once"}},
                })

            result, events = call(
                "session/prompt",
                {"sessionId": session_id, "prompt": [{"type": "text", "text": "permission test"}]},
                on_message=allow_permission,
                timeout=30,
            )
            assert permission_seen, events
            assert result.get("stopReason") == "end_turn", result
            assert "permission completed" in text_chunks(events), events
            assert (workspace / "permission-ok").exists(), "the approved command did not run"

    print("ACP initialize, streaming, cancellation, and permission checks passed")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: scripts/check_acp.py <vouy-binary>")
    run(Path(sys.argv[1]).resolve())
