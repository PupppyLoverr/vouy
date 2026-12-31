import base64
import hashlib
import socket
import ssl
import subprocess
import sys
import tempfile
import threading

folder = tempfile.mkdtemp()
subprocess.run(
    ["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=vouy", "-keyout", f"{folder}/key.pem", "-out", f"{folder}/cert.pem"],
    check=True,
    capture_output=True,
)
cert = ssl.PEM_cert_to_DER_cert(open(f"{folder}/cert.pem").read())
pin = base64.urlsafe_b64encode(hashlib.sha256(cert).digest()).decode().rstrip("=")
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(f"{folder}/cert.pem", f"{folder}/key.pem")
asked = []


def head(stream):
    data = b""
    while b"\r\n\r\n" not in data:
        more = stream.recv(4096)
        if not more:
            return ""
        data += more
    return data.decode(errors="replace")


def serve(raw):
    try:
        stream = context.wrap_socket(raw, server_side=True)
        first = head(stream)
        line = first.split("\r\n")[0]
        where = line.split(" ")[1] if line.startswith("CONNECT ") else line
        if "proxy-authorization" not in first.lower():
            stream.sendall(b"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"Vouy\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            return
        asked.append(where)
        if not where.startswith(("localhost:", "127.0.0.1:", "[::1]:")):
            stream.sendall(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            return
        stream.sendall(b"HTTP/1.1 200 Connected\r\n\r\n")
        while head(stream):
            page = f"<title>through {where}</title>".encode()
            stream.sendall(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: %d\r\n\r\n%s" % (len(page), page))
    except OSError:
        pass
    finally:
        raw.close()


door = socket.create_server(("127.0.0.1", 0))


def wait():
    while True:
        raw, _ = door.accept()
        threading.Thread(target=serve, args=(raw,), daemon=True).start()


threading.Thread(target=wait, daemon=True).start()
ran = subprocess.run([sys.argv[1], str(door.getsockname()[1]), pin], capture_output=True, text=True, timeout=120)
print(ran.stdout.strip())
print(ran.stderr.strip()[-600:])
print("asked the server for:", ", ".join(sorted(set(asked))) or "nothing")
bad = [a for a in asked if not a.startswith(("localhost:", "127.0.0.1:"))]
good = "localhost: through localhost:39999" in ran.stdout and "127.0.0.1: through 127.0.0.1:39998" in ran.stdout and "outside: true" in ran.stdout
sys.exit(0 if good and not bad else 1)
