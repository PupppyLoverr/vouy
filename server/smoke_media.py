import base64,json,sys,time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
PNG=base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")
MP3=b"ID3\x03\x00\x00\x00\x00\x00\x00smoke-speech"
class H(BaseHTTPRequestHandler):
    def log_message(s,*a): pass
    def send(s,code,body,kind):
        s.send_response(code); s.send_header("content-type",kind); s.send_header("content-length",str(len(body))); s.end_headers(); s.wfile.write(body)
    def do_POST(s):
        r=json.loads(s.rfile.read(int(s.headers["content-length"])))
        open(sys.argv[2],"a").write(json.dumps({"path":s.path,"auth":s.headers.get("authorization"),"body":r})+"\n")
        if s.headers.get("authorization")!="Bearer sk-smoke-media-4f2a9c1d":
            return s.send(401,json.dumps({"error":{"message":"Incorrect API key provided"}}).encode(),"application/json")
        if "SLOW" in json.dumps(r): time.sleep(20)
        if s.path=="/v1/images/generations":
            return s.send(200,json.dumps({"data":[{"b64_json":base64.b64encode(PNG).decode()}]}).encode(),"application/json")
        if s.path=="/v1/audio/speech":
            return s.send(200,MP3,"audio/mpeg")
        s.send(404,b"{}","application/json")
ThreadingHTTPServer(("127.0.0.1",int(sys.argv[1])),H).serve_forever()
