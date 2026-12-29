// Checks a running server the way the app uses it, and that its box holds.
//   bun server/smoke.ts <link> [boxed]
// Its model must be server/smoke_model.py, which runs what the message says.

const [link, boxed] = [new URL(process.argv[2]!.replace("vouy://", "https://")), process.argv[3] === "boxed"];
const fail = (why: string): never => { console.error("FAILED:", why); process.exit(1); };
const need = (ok: unknown, why: string) => { if (!ok) fail(why); console.log("ok", why); };
setTimeout(() => fail("took over a minute"), 60_000);

const open = async (hello: object) => {
  const ws = new WebSocket(`wss://${link.host}/`, { tls: { rejectUnauthorized: false } } as any);
  const waiting: ((v: any) => void)[] = [], got: any[] = [];
  ws.onmessage = (m) => { const v = JSON.parse(String(m.data)); const w = waiting.shift(); w ? w(v) : got.push(v); };
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("no connection")); });
  const next = () => new Promise<any>((ok) => (got.length ? ok(got.shift()) : waiting.push(ok)));
  ws.send(JSON.stringify(hello));
  return { ws, next, first: await next() };
};

const code = link.searchParams.get("code");
const { key } = (await open({ do: "pair", code, name: "smoke" })).first;
need(key, "a link connects an app");
need(!(await open({ do: "pair", code, name: "again" })).first.ok, "a link works once");
need(!(await open({ do: "folders", key: "guess" })).first.ok, "a wrong key is refused");
const { path } = (await open({ do: "new_folder", key, name: `smoke-${Date.now()}` })).first;
need(path, "a project can be made");
need(!(await open({ do: "new_folder", key, name: "../../data/x" })).first.ok, "a project stays in its place");

const { ws, next, first } = await open({ do: "engine", key });
need(first.ok, "the engine starts");
let id = 0, said = "", asked = 0;
const call = async (method: string, params: object) => {
  const mine = ++id;
  ws.send(JSON.stringify({ jsonrpc: "2.0", id: mine, method, params }));
  for (;;) {
    const v = await next();
    if (v.method === "session/request_permission") {
      asked++;
      const optionId = v.params.options.find((o: any) => o.kind === "allow_once").optionId;
      ws.send(JSON.stringify({ jsonrpc: "2.0", id: v.id, result: { outcome: { outcome: "selected", optionId } } }));
    } else if (v.method) said += v.params?.update?.content?.text ?? "";
    else if (v.id === mine) return v.error ? fail(`${method}: ${v.error.message}`) : v.result;
  }
};
await call("initialize", { protocolVersion: 1, clientCapabilities: {}, clientInfo: { name: "smoke", title: "smoke", version: "0" } });
const { sessionId } = await call("session/new", { cwd: path, mcpServers: [] });
const shell = async (command: string) => {
  said = "";
  await call("session/prompt", { sessionId, prompt: [{ type: "text", text: `RUN:${command}:END` }] });
  return said;
};
const out = await shell("echo hi > made.txt && echo SAVED-$(cat made.txt); echo UID-$(id -u)");
need(asked > 0, "it asks before it runs a command");
need(out.includes("SAVED-hi"), "a command runs in the project");
if (boxed) {
  need(out.includes("UID-10001"), "agents are not root");
  const tried = await shell("cat /data/gate/key.pem && echo READ-KEY; ls /data/gate/devices && echo READ-LIST; touch /usr/bin/x && echo WROTE-SYSTEM; grep CapEff /proc/self/status");
  need(!/READ-KEY|READ-LIST/.test(tried.replace(/RUN:.*?:END/gs, "")), "agents can't read the server's keys");
  need(!tried.replace(/RUN:.*?:END/gs, "").includes("WROTE-SYSTEM"), "agents can't change the system");
  need(tried.includes("0000000000000000"), "agents have no special rights");
}
console.log("All good");
process.exit(0);
