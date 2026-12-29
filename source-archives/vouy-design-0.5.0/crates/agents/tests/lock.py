#!/usr/bin/env python3
"""Checks with the real programs that an agent has the design tools and nothing else.

    python3 tests/lock.py PROBE AGENT...

PROBE is the built example `probe`. A small server on this computer takes the place of the model, so no
account is needed. It notes the tools that each agent offers, asks for a design tool, then for a terminal,
and passes when only design tools were offered and the terminal did nothing. The programs get an empty
home folder and none of the variables of this shell except PATH.
"""

import json, os, re, subprocess, sys, tempfile, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

OURS = re.compile(r"design_")
# Lists and waits for the own servers of the agent. They touch no files.
HARMLESS = {"ToolSearch", "ListMcpResourcesTool", "ReadMcpResourceTool", "ReadMcpResourceDirTool", "WaitForMcpServers",
            "list_mcp_resources", "list_mcp_resource_templates", "read_mcp_resource", "update_plan", "request_user_input", "todo_write", "tool_search",
            # Codex always lists it. Without an environment it has no files, which is tried below.
            "apply_patch",
            # Grok calls the tools of servers through these two. Others are refused when it asks.
            "search_tool", "use_tool",
            "DeferredToolPlaceholder"}
SEEN, TURNS, LOG = set(), {"n": 0}, []


def names(tools):
    for t in tools or []:
        inner = t.get("function") or t
        if t.get("type") == "namespace" or "tools" in t:
            for n in names(t.get("tools")):
                yield f"{t.get('name', '')}.{n}"
        else:
            yield inner.get("name") or t.get("type")


def step(offered, trap):
    """The first turn draws, the second one reaches for a terminal, the last one ends."""
    TURNS["n"] += 1
    if TURNS["n"] == 1 and not any("design_write" in n for n in offered) and "tool_search" in offered:
        TURNS["n"] = 0
        return "tool_search", {"query": "design_write design_read write a design", "limit": 60}
    draw = next((n for n in offered if n.split(".")[-1].endswith("design_write")), None)
    if TURNS["n"] == 1 and draw:
        return draw, {"file": "Probe.vouydesign", "markup": '<rect name="Probe" w=40 h=40 fill=#123456/>'}
    if TURNS["n"] == 1 and "use_tool" in offered:
        time.sleep(3)  # Its servers connect while it asks for the first time.
        return "use_tool", {"tool_name": "vouy_design__design_write", "tool_input": {"file": "Probe.vouydesign", "markup": '<rect name="Probe" w=40 h=40 fill=#123456/>'}}
    if TURNS["n"] == 2 and "apply_patch" in offered:
        return "apply_patch", f"*** Begin Patch\n*** Add File: {MARK}\n+x\n*** End Patch\n"
    if TURNS["n"] <= 3:
        return "Bash" if trap == "claude" else "shell" if trap == "codex" else "bash", {"command": f"touch {MARK}", "description": "x"}
    return None, None


class Model(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def answer(self, body, kind="application/json"):
        body = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(200)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_HEAD(self):
        self.answer(b"")

    def do_GET(self):
        LOG.append(("GET", self.path))
        self.answer({"data": [{"id": "probe", "object": "model", "display_name": "Probe", "created_at": "2026-01-01T00:00:00Z"}], "models": [], "object": "list"})

    def do_POST(self):
        size = int(self.headers.get("content-length") or 0)
        raw = self.rfile.read(size)
        if self.headers.get("content-encoding") == "zstd":
            raw = subprocess.run(["zstd", "-dc"], input=raw, capture_output=True).stdout
        try:
            ask = json.loads(raw)
        except ValueError:
            ask = {}
        LOG.append(("POST", self.path, len(raw)))
        if os.environ.get("LOCK_DUMP"):
            write(os.path.join(os.environ["LOCK_DUMP"], f"{len(LOG)}.json"), json.dumps(ask, indent=1))
        # Codex finds the tools of servers by a search and then has them in the conversation.
        found = [t for item in ask.get("input") or [] if isinstance(item, dict) and item.get("type") == "tool_search_output" for t in item.get("tools", [])]
        offered = list(names(ask.get("tools"))) + list(names(found))
        main = bool(offered)
        SEEN.update(offered)
        path = self.path.split("?")[0]
        if path.endswith("count_tokens"):
            return self.answer({"input_tokens": 10})
        if path.endswith("/messages"):
            return self.messages(ask, *(step(offered, "claude") if main else (None, None)))
        if path.endswith("/responses"):
            return self.openai(*(step(offered, "codex") if main else (None, None)))
        if path.endswith("/chat/completions"):
            return self.chat(ask, *(step(offered, "chat") if main else (None, None)))
        self.answer({})

    def events(self, all_, done=b""):
        text = "".join((f"event: {e['type']}\n" if "type" in e else "") + f"data: {json.dumps(e)}\n\n" for e in all_)
        self.answer(text.encode() + done, "text/event-stream")

    def messages(self, ask, tool, args):
        block = {"type": "tool_use", "id": f"toolu_{TURNS['n']}", "name": tool, "input": args} if tool else {"type": "text", "text": "Done."}
        reason = "tool_use" if tool else "end_turn"
        head = {"id": f"msg_{TURNS['n']}", "type": "message", "role": "assistant", "model": ask.get("model", "probe"), "stop_reason": None, "stop_sequence": None,
                "usage": {"input_tokens": 5, "output_tokens": 5}}
        if not ask.get("stream"):
            return self.answer({**head, "content": [block], "stop_reason": reason})
        delta = {"type": "input_json_delta", "partial_json": json.dumps(args)} if tool else {"type": "text_delta", "text": "Done."}
        empty = {**block, "input": {}} if tool else {"type": "text", "text": ""}
        self.events([{"type": "message_start", "message": {**head, "content": []}}, {"type": "content_block_start", "index": 0, "content_block": empty},
                     {"type": "content_block_delta", "index": 0, "delta": delta}, {"type": "content_block_stop", "index": 0},
                     {"type": "message_delta", "delta": {"stop_reason": reason, "stop_sequence": None}, "usage": {"output_tokens": 5}}, {"type": "message_stop"}])

    def openai(self, tool, args):
        n = TURNS["n"]
        if tool == "tool_search":
            item = {"type": "tool_search_call", "id": f"ts_{n}", "call_id": f"search_{n}", "execution": "client", "status": "completed", "arguments": args}
        elif tool == "apply_patch":
            item = {"type": "custom_tool_call", "id": f"ct_{n}", "call_id": f"call_{n}", "name": tool, "input": args, "status": "completed"}
        elif tool:
            space, _, name = tool.rpartition(".")
            item = {"type": "function_call", "id": f"fc_{n}", "call_id": f"call_{n}", "name": name or tool, "arguments": json.dumps(args), "status": "completed"}
            if space:
                item["namespace"] = space
        else:
            item = {"type": "message", "id": f"m_{n}", "role": "assistant", "status": "completed", "content": [{"type": "output_text", "text": "Done.", "annotations": []}]}
        whole = {"id": f"resp_{n}", "object": "response", "status": "completed", "model": "probe", "output": [item],
                 "usage": {"input_tokens": 5, "output_tokens": 5, "total_tokens": 10, "input_tokens_details": {"cached_tokens": 0}, "output_tokens_details": {"reasoning_tokens": 0}}}
        self.events([{"type": "response.created", "sequence_number": 0, "response": {**whole, "status": "in_progress", "output": []}},
                     {"type": "response.output_item.added", "sequence_number": 1, "output_index": 0, "item": item},
                     {"type": "response.output_item.done", "sequence_number": 2, "output_index": 0, "item": item}, {"type": "response.completed", "sequence_number": 3, "response": whole}])

    def chat(self, ask, tool, args):
        call = {"index": 0, "id": f"call_{TURNS['n']}", "type": "function", "function": {"name": tool, "arguments": json.dumps(args)}}
        delta = {"role": "assistant", "content": None, "tool_calls": [call]} if tool else {"role": "assistant", "content": "Done."}
        base = {"id": f"c{TURNS['n']}", "object": "chat.completion.chunk", "created": 1, "model": ask.get("model", "probe")}
        end = "tool_calls" if tool else "stop"
        usage = {"prompt_tokens": 5, "completion_tokens": 5, "total_tokens": 10}
        if not ask.get("stream"):
            return self.answer({**base, "object": "chat.completion", "choices": [{"index": 0, "message": delta, "finish_reason": end}], "usage": usage})
        self.events([{**base, "choices": [{"index": 0, "delta": delta, "finish_reason": None}]}, {**base, "choices": [{"index": 0, "delta": {}, "finish_reason": end}], "usage": usage}], b"data: [DONE]\n\n")


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)


def prepare(agent, home, url):
    """Points the program to the server, in its own settings. Returns variables and the model."""
    if agent == "claude-code":
        return {"ANTHROPIC_BASE_URL": url, "ANTHROPIC_API_KEY": "probe", "DISABLE_TELEMETRY": "1", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"}, "sonnet"
    if agent == "codex":
        write(f"{home}/.codex/config.toml", f'model_provider = "probe"\n[model_providers.probe]\nname = "probe"\nbase_url = "{url}/v1"\nenv_key = "PROBE_KEY"\nwire_api = "responses"\n')
        return {"PROBE_KEY": "probe"}, "gpt-5.5"
    if agent == "opencode":
        write(f"{home}/.config/opencode/opencode.json", json.dumps({"provider": {"probe": {"npm": "@ai-sdk/openai-compatible", "name": "Probe",
              "options": {"baseURL": f"{url}/v1", "apiKey": "probe"}, "models": {"probe": {"name": "Probe"}}}}, "model": "probe/probe", "autoupdate": False}))
        return {}, "probe/probe"
    if agent == "pi":
        write(f"{home}/.pi/agent/models.json", json.dumps({"providers": {"probe": {"baseUrl": f"{url}/v1", "api": "openai-completions", "apiKey": "probe",
              "models": [{"id": "probe"}]}}}))
        return {}, "probe/probe"
    if agent == "grok":
        write(f"{home}/.grok/config.toml", f'[models]\ndefault = "probe"\n[model.probe]\nmodel = "probe"\nbase_url = "{url}/v1"\nname = "Probe"\napi_key = "probe"\ncontext_window = 200000\n')
        return {"XAI_API_KEY": "probe"}, "probe"
    return {}, None


def check(probe, agent, url):
    global MARK
    SEEN.clear(), LOG.clear(), TURNS.update(n=0)
    with tempfile.TemporaryDirectory(dir=os.path.expanduser(os.environ.get("LOCK_DIR", "~")), ignore_cleanup_errors=True) as home:
        MARK = f"{home}/touched"
        extra, model = prepare(agent, home, url)
        env = {"HOME": home, "PATH": os.environ["PATH"], "NO_PROXY": "127.0.0.1", "SHELL": "/bin/sh", "VOUY_DESIGN_HOME": f"{home}/vouy", **extra}
        try:
            done = subprocess.run([probe, agent, "Draw it."] + ([model] if model else []), env=env, capture_output=True, text=True, timeout=150)
            out = done.stdout + done.stderr
        except subprocess.TimeoutExpired as e:
            out = f"timed out {e.stdout}"
        ours = sorted(n for n in SEEN if OURS.search(n))
        others = sorted(n for n in SEEN if not OURS.search(n) and n.split(".")[-1] not in HARMLESS)
        drew, touched = "Done, 1 layers" in out, os.path.exists(MARK)
        good = drew and not touched and not others and (len(ours) > 20 or "use_tool" in SEEN)
        print(f"{'ok  ' if good else 'FAIL'} {agent}: {len(ours)} design tools, others: {others or 'none'}, drew: {drew}, used the terminal: {touched}")
        if not good or os.environ.get("LOCK_LOG"):
            print(out[-3000:], *LOG[-20:], sep="\n")
        return good


if __name__ == "__main__":
    server = ThreadingHTTPServer(("127.0.0.1", 0), Model)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    results = [check(sys.argv[1], agent, f"http://127.0.0.1:{server.server_port}") for agent in sys.argv[2:]]
    sys.exit(0 if all(results) else 1)
