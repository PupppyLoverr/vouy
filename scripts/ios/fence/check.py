import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

asked = []


class Site(BaseHTTPRequestHandler):
    def do_GET(self):
        asked.append(self.path)
        other = second.server_address[1]
        page = f"<title>home</title><img src='http://localhost:{other}/home-img'><script>fetch('http://localhost:{other}/home-fetch').catch(function () {{}})</script>".encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Content-Length", str(len(page)))
        self.end_headers()
        self.wfile.write(page)

    def log_message(self, *_):
        pass


first = ThreadingHTTPServer(("127.0.0.1", 0), Site)
second = ThreadingHTTPServer(("127.0.0.1", 0), Site)
for s in (first, second):
    threading.Thread(target=s.serve_forever, daemon=True).start()
ran = subprocess.run([sys.argv[1], str(first.server_address[1]), str(second.server_address[1])], capture_output=True, text=True, timeout=120)
print(ran.stdout.strip())
print(ran.stderr.strip()[-600:])
print("asked the site for:", ", ".join(asked) or "nothing")
want = {"/open-img", "/open-frame", "/home", "/home-img", "/home-fetch"}
missing = want - set(asked)
leaked = [a for a in asked if a.startswith("/outside")]
print("missing:", ", ".join(sorted(missing)) or "nothing", "| leaked:", ", ".join(leaked) or "nothing")
sys.exit(1 if ran.returncode or missing or leaked else 0)
