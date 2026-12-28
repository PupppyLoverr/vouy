#!/usr/bin/env python3
"""Plays the language model for Vouy: a chat completions server that follows a script.

usage: model.py PORT SCRIPT LOG

Step N of the script answers the N-th turn after the last user message:
  {"tool": NAME, "arguments": {...}}   asks for a tool, through the toolbox when it is not offered directly
  {"text": "..."}                      ends the turn
A string "{find PATTERN}" becomes the first group of PATTERN in the tool results so far, looking at the
newest first. Every request goes to LOG, one JSON value on each line.
"""
import json
import re
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT, SCRIPT, LOG = int(sys.argv[1]), sys.argv[2], sys.argv[3]
with open(SCRIPT, encoding="utf-8") as file:
    STEPS = json.load(file)


def text_of(content):
    if isinstance(content, list):
        return "".join(part.get("text", "") for part in content if isinstance(part, dict))
    return content or ""


def fill(value, results):
    if isinstance(value, dict):
        return {key: fill(inner, results) for key, inner in value.items()}
    if isinstance(value, list):
        return [fill(inner, results) for inner in value]
    if not isinstance(value, str):
        return value

    def find(match):
        found = (re.search(match.group(1), result) for result in reversed(results))
        return next((hit.group(1) for hit in found if hit), "NOT-FOUND")

    return re.sub(r"\{find (.+)\}", find, value)


def answer(request):
    messages = request.get("messages", [])
    offered = [tool["function"]["name"] for tool in request.get("tools") or []]
    if not offered:
        return {"text": "No tools were offered."}
    asked = max((i for i, m in enumerate(messages) if m["role"] == "user"), default=-1)
    turn = sum(m["role"] == "assistant" for m in messages[asked + 1:])
    results = [text_of(m.get("content")) for m in messages if m["role"] == "tool"]
    step = STEPS[min(turn, len(STEPS) - 1)]
    if "text" in step:
        return {"text": fill(step["text"], results)}
    name, arguments = step["tool"], fill(step.get("arguments", {}), results)
    if name in offered:
        return {"tool": name, "arguments": arguments}
    return {"tool": "toolbox", "arguments": {"run": name, "arguments": arguments}}


def chunks(request):
    step = answer(request)
    if "tool" in step:
        function = {"name": step["tool"], "arguments": json.dumps(step["arguments"])}
        call = {"index": 0, "id": "call_%d" % len(request["messages"]), "type": "function", "function": function}
        deltas, finish = [{"role": "assistant", "content": ""}, {"tool_calls": [call]}], "tool_calls"
    else:
        deltas, finish = [{"role": "assistant", "content": step["text"]}], "stop"
    for delta in deltas:
        yield [{"index": 0, "delta": delta, "finish_reason": None}]
    yield [{"index": 0, "delta": {}, "finish_reason": finish}]


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def start(self, kind):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Connection", "close")
        self.end_headers()

    def do_GET(self):
        self.start("application/json")
        self.wfile.write(json.dumps({"object": "list", "data": [{"id": "mock-1", "object": "model"}]}).encode())

    def body(self):
        if (self.headers.get("Transfer-Encoding") or "").lower() != "chunked":
            return self.rfile.read(int(self.headers.get("Content-Length") or 0))
        data = b""
        while size := int(self.rfile.readline().split(b";")[0], 16):
            data += self.rfile.read(size)
            self.rfile.readline()
        self.rfile.readline()
        return data

    def do_POST(self):
        request = json.loads(self.body())
        with open(LOG, "a", encoding="utf-8") as log:
            log.write(json.dumps(request) + "\n")
        self.start("text/event-stream")
        base = {"id": "chatcmpl-1", "object": "chat.completion.chunk", "created": 0, "model": "mock-1"}
        for choices in chunks(request):
            self.wfile.write(b"data: " + json.dumps(dict(base, choices=choices)).encode() + b"\n\n")
        self.wfile.write(b"data: [DONE]\n\n")


ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
