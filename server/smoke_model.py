import json,sys,time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
class H(BaseHTTPRequestHandler):
    def log_message(s,*a): pass
    def do_GET(s):
        b=json.dumps({"object":"list","data":[{"id":"fake-1","object":"model"}]}).encode(); s.send_response(200); s.send_header("content-type","application/json"); s.send_header("content-length",str(len(b))); s.end_headers(); s.wfile.write(b)
    def do_POST(s):
        r=json.loads(s.rfile.read(int(s.headers["content-length"])))
        open(sys.argv[2],"a").write(json.dumps({"auth":s.headers.get("authorization"),"tools":[t["function"]["name"] for t in r.get("tools",[])],"last":r["messages"][-1]})+"\n")
        open(sys.argv[2]+".sys","a").write(json.dumps("".join(m["content"] if isinstance(m["content"],str) else json.dumps(m["content"]) for m in r["messages"] if m["role"]=="system"))+"\n")
        last=r["messages"][-1]; text=json.dumps(last)
        users=[m for m in r["messages"] if m["role"]=="user"]; u=json.dumps(users[-1]) if users else ""
        names=[t["function"]["name"] for t in r.get("tools",[])]
        if last["role"]=="user" and "FAIL-NOW" in u:
            b=json.dumps({"error":{"message":"Cannot find module d3-scale","type":"invalid_request_error"}}).encode(); s.send_response(400); s.send_header("content-type","application/json"); s.send_header("content-length",str(len(b))); s.end_headers(); s.wfile.write(b); return
        s.send_response(200); s.send_header("content-type","text/event-stream"); s.end_headers()
        def ev(d,f=None): s.wfile.write(("data: "+json.dumps({"id":"x","object":"chat.completion.chunk","model":"fake-1","choices":[{"index":0,"delta":d,"finish_reason":f}]})+"\n\n").encode()); s.wfile.flush()
        c=users[-1]["content"] if users else ""; ut=c if isinstance(c,str) else "".join(p.get("text","") for p in c)
        if last["role"]=="user" and "TOOL:" in ut and ut.split("TOOL:")[1].split(":")[0] in names:
            name,args=ut.split("TOOL:")[1].split(":END")[0].split(":",1)
            ev({"role":"assistant","tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":name,"arguments":args}}]}); ev({},"tool_calls")
        elif last["role"]=="user" and "RUN:" in u and names:
            cmd=u.split("RUN:")[1].split(":END")[0]
            tool=next((n for n in names if n in("bash","shell","run_command","exec","terminal")),names[0])
            args={"command":cmd,"yield_time_ms":3000} if "RUN:BG " in u else {"command":cmd}
            if "RUN:BG " in u: args["command"]=cmd[3:]
            ev({"role":"assistant","tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":tool,"arguments":json.dumps(args)}}]}); ev({},"tool_calls")
        else:
            if "SLOW" in u: time.sleep(5)
            if "HOLD" in u and last["role"]=="user": time.sleep(40)
            ev({"role":"assistant","content":"done: "+(text[:300] if last["role"]=="tool" else "hello")}); ev({},"stop")
        s.wfile.write(b"data: [DONE]\n\n")
ThreadingHTTPServer(("127.0.0.1",int(sys.argv[1])),H).serve_forever()
