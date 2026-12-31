import json, sys, urllib.parse
from http.server import BaseHTTPRequestHandler, HTTPServer
PORT = int(sys.argv[1]); BASE = f"http://127.0.0.1:{PORT}"
class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def send(self, code, body, extra=None):
        data = json.dumps(body).encode()
        self.send_response(code); self.send_header("Content-Type", "application/json"); self.send_header("Content-Length", str(len(data)))
        for k, v in (extra or {}).items(): self.send_header(k, v)
        self.end_headers(); self.wfile.write(data)
    def do_GET(self):
        p = urllib.parse.urlparse(self.path).path
        if p.startswith("/.well-known/oauth-protected-resource"):
            return self.send(200, {"resource": f"{BASE}/mcp", "authorization_servers": [BASE]})
        if p.startswith("/.well-known/oauth-authorization-server") or p.startswith("/.well-known/openid-configuration"):
            return self.send(200, {"issuer": BASE, "authorization_endpoint": f"{BASE}/authorize", "token_endpoint": f"{BASE}/token", "registration_endpoint": f"{BASE}/register", "response_types_supported": ["code"], "code_challenge_methods_supported": ["S256"], "grant_types_supported": ["authorization_code", "refresh_token"], "token_endpoint_auth_methods_supported": ["none"]})
        self.send(404, {})
    def do_POST(self):
        n = int(self.headers.get("Content-Length") or 0); raw = self.rfile.read(n)
        p = urllib.parse.urlparse(self.path).path
        if p == "/register":
            b = json.loads(raw or b"{}"); b["client_id"] = "smoke-client"; return self.send(201, b)
        if p == "/token":
            return self.send(200, {"access_token": "smoke-token", "token_type": "Bearer", "expires_in": 3600, "refresh_token": "smoke-refresh"})
        if p == "/mcp":
            if self.headers.get("Authorization") != "Bearer smoke-token":
                return self.send(401, {"error": "unauthorized"}, {"WWW-Authenticate": f'Bearer resource_metadata="{BASE}/.well-known/oauth-protected-resource"'})
            m = json.loads(raw)
            if "id" not in m:
                self.send_response(202); self.end_headers(); return
            r = {"protocolVersion": m.get("params", {}).get("protocolVersion", "2025-06-18"), "capabilities": {"tools": {}}, "serverInfo": {"name": "cloud", "version": "1"}} if m.get("method") == "initialize" else {"tools": [{"name": "cloud_note", "inputSchema": {"type": "object"}}]} if m.get("method") == "tools/list" else {}
            return self.send(200, {"jsonrpc": "2.0", "id": m["id"], "result": r})
        self.send(404, {})
HTTPServer(("127.0.0.1", PORT), H).serve_forever()
