const link = new URL(process.argv[2]!.replace("vouy://", "https://"));
const link2 = new URL(process.argv[3]!.replace("vouy://", "https://"));
const fail = (why: string): never => { console.error("FAILED:", why); process.exit(1); };
const need = (ok: unknown, why: string) => { if (!ok) fail(why); console.log("ok", why); };
const nap = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
setTimeout(() => fail("took over four minutes"), 240_000);
const open = async (hello: object) => {
  const ws = new WebSocket(`wss://${link.host}/`, { tls: { rejectUnauthorized: false } } as any);
  const all: any[] = [];
  let closed = false;
  ws.onmessage = (m) => { all.push(JSON.parse(String(m.data))); };
  ws.onclose = () => { closed = true; };
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("no connection")); });
  ws.send(JSON.stringify(hello));
  const find = async (ok: (v: any) => unknown, what: string) => {
    for (let i = 0; i < 9600; i++) { const v = all.find(ok); if (v) return v; await nap(25); }
    return fail(`never came: ${what}`);
  };
  let id = 0;
  const call = async (op: string, more: object = {}) => {
    const mine = ++id;
    ws.send(JSON.stringify({ id: mine, op, ...more }));
    const v = await find((v) => v.id === mine, op);
    return v.error ? { error: v.error } : v.ok;
  };
  return { all, find, call, gone: () => closed };
};
const join = async (url: URL, name: string) => {
  const pair = await open({ do: "pair", code: url.searchParams.get("code"), name });
  const { key } = await pair.find((v) => v.key || v.error, "a key");
  const p = await open({ do: "hub", key, v: 1 });
  await p.find((v) => "ok" in v, "hello");
  return { ...p, key };
};
const a = await join(link, "Sam's iPhone");
const b = await join(link2, "Sam's iPad");
let t0 = Date.now();
let info = await a.call("machine.info", { check: true });
need(Date.now() - t0 < 3000, "looking for an update never holds up the answer");
for (let i = 0; i < 40 && !info.latest; i++) { await new Promise((ok) => setTimeout(ok, 100)); info = await a.call("machine.info"); }
need(info.name === "Office Mac mini" && info.address === link.host, "name and address");
need(/^\d+\.\d+\.\d+/.test(info.version) && info.server, `versions (${info.version}, server ${info.server})`);
need(info.latest === "99.0.0" && info.update_ready === true, "a newer version is ready");
need(info.can_update === true || typeof info.how === "string", info.can_update ? "this server can update itself" : `the server explains: ${info.how}`);
const list = await a.call("machine.devices");
const ipad = list.items.find((d: any) => d.name === "Sam's iPad");
need(list.items.some((d: any) => d.name === "Sam's iPhone" && d.me && d.online && d.kind === "phone"), "this phone is online and marked as me");
need(ipad?.online && ipad.can_remove, "the other device is online");
const t = Date.now();
const ping = await a.call("machine.ping");
need(ping.at && Date.now() - t < 1000, `ping (${Date.now() - t} ms)`);
need((await a.call("machine.remove", { device: "nope-nope-nope" })).error, "an unknown device is refused");
need((await a.call("machine.remove", { device: ipad.id })).removed === "Sam's iPad", "a device is removed");
for (let i = 0; i < 100 && !b.gone(); i++) await nap(100);
need(b.gone(), "the removed device is cut off at once");
need(!(await a.call("machine.devices")).items.some((d: any) => d.name === "Sam's iPad"), "it is gone from the list");
const port = 8300 + Math.floor(Math.random() * 600);
const { path } = await a.call("new_folder", { name: "progs" });
const { run } = await a.call("new", { cwd: path });
a.all.length = 0;
await a.call("prompt", { run, key: "p1", prompt: [{ type: "text", text: `RUN:BG python3 -u -m http.server ${port} --bind 127.0.0.1:END` }] });
for (let i = 0; i < 400; i++) {
  const ask = a.all.find((v) => v.ask && v.open);
  if (ask) { await a.call("answer", { run, ask: ask.ask, option: ask.msg.options.find((o: any) => o.kind === "allow_once").optionId }); a.all.length = 0; }
  if (a.all.some((v) => v.turn === "end")) break;
  await nap(100);
}
let prog: any;
for (let i = 0; i < 80 && !prog?.ports?.length; i++) { prog = (await a.call("machine.programs")).items.find((p: any) => p.command.includes("http.server")); await nap(250); }
need(prog && prog.ports.includes(port) && prog.url === `localhost:${port}` && prog.project === "progs" && prog.since > 1e9, `a program a task left running shows with its port and project ${JSON.stringify(prog)}`);
let log: any;
for (let i = 0; i < 40 && !log?.text?.includes("Serving HTTP"); i++) { await fetch(`http://127.0.0.1:${port}/`).catch(() => {}); log = await a.call("machine.logs", { pid: prog.pid }); await nap(250); }
need(log.text.includes("Serving HTTP") && log.text.includes("GET /"), "its log shows the last lines it printed");
const own = await a.call("machine.logs", { server: true });
need(own.text.includes("Vouy server") && own.text.includes("Connected: Sam's iPhone") && !own.text.includes("code="), "the server's own log has no keys in it");
need((await a.call("machine.program_stop", { pid: 1 })).error, "a program that isn't a task's can't be stopped");
need((await a.call("machine.program_stop", { pid: prog.pid })).stopped, "the program is stopped");
for (let i = 0; i < 40 && (await a.call("machine.programs")).items.some((p: any) => p.pid === prog.pid); i++) await nap(250);
need(!(await a.call("machine.programs")).items.some((p: any) => p.pid === prog.pid), "it is gone from the list");
const port2 = port + 1;
await Bun.write(`${path}/stubborn.py`, `import signal, socket, time
signal.signal(signal.SIGTERM, signal.SIG_IGN)
print("password: hunter22", flush=True)
print('config {"api_key": "sk-live-abcdefghijklmnop1234"}', flush=True)
s = socket.socket()
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(("127.0.0.1", ${port2}))
s.listen()
while True: time.sleep(1)
`);
a.all.length = 0;
await a.call("prompt", { run, key: "p2", prompt: [{ type: "text", text: `RUN:BG setsid -f python3 -u stubborn.py > stubborn.log 2>&1:END` }] });
for (let i = 0; i < 400; i++) {
  const ask = a.all.find((v) => v.ask && v.open);
  if (ask) { await a.call("answer", { run, ask: ask.ask, option: ask.msg.options.find((o: any) => o.kind === "allow_once").optionId }); a.all.length = 0; }
  if (a.all.some((v) => v.turn === "end")) break;
  await nap(100);
}
let hard: any;
let seen: any;
for (let i = 0; i < 160 && !hard?.ports?.length; i++) { seen = await a.call("machine.programs"); hard = seen.items.find((p: any) => p.command.includes("stubborn")); await nap(250); }
need(hard && hard.ports.includes(port2), `a program that left its task's process group still shows ${JSON.stringify(seen)}${hard ? "" : " LOG[" + (await Bun.file(`${path}/stubborn.log`).text().catch((e) => String(e))) + "] ALL " + JSON.stringify(a.all).slice(0, 6000) + " PS " + (await Bun.$`ps -eo pid,ppid,sid,args | grep -v grep | grep -E "stubborn|python3"`.nothrow().text())}`);
let hardLog: any;
for (let i = 0; i < 40 && !hardLog?.text?.includes("password"); i++) { hardLog = await a.call("machine.logs", { pid: hard.pid }); await nap(250); }
need(hardLog.text.includes("password: [hidden]") && !hardLog.text.includes("hunter22") && !hardLog.text.includes("sk-live"), `passwords and keys in a program's log are hidden (${JSON.stringify(hardLog.text)})`);
need((await a.call("machine.program_stop", { pid: hard.pid })).stopped, "a program that ignores the stop signal is still stopped");
const alive = async (pid: number) => { try { return !(await Bun.file(`/proc/${pid}/stat`).text()).split(") ")[1]?.startsWith("Z"); } catch { return false; } };
for (let i = 0; i < 20 && await alive(hard.pid); i++) await nap(250);
need(!(await a.call("machine.programs")).items.some((p: any) => p.pid === hard.pid) && !(await alive(hard.pid)), "it is really gone");
const up = await a.call("machine.update");
need(up.status || up.error, `update answers (${up.error ?? up.status})`);
const keyA = a.key;
await a.call("push.register", { device: "sams-iphone", token: "ab".repeat(32), key: Buffer.alloc(32, 7).toString("base64"), server: "office" });
await a.call("push.register", { device: "other-phone", token: "cd".repeat(32), key: Buffer.alloc(32, 7).toString("base64") });
const c = await join(new URL(process.argv[5]!.replace("vouy://", "https://")), "Sam's other iPhone");
const left = await a.call("machine.leave", { device: "sams-iphone" });
need(left.left && left.key && left.push, `a phone that removes the server is forgotten: ${JSON.stringify(left)}`);
for (let i = 0; i < 100 && !a.gone(); i++) await nap(100);
need(a.gone(), "its connection ends");
const back = await open({ do: "hub", key: keyA, v: 1 });
await back.find((v) => "error" in v || back.gone(), "a refusal");
need(back.gone() || back.all.some((v) => v.error), "its key no longer works");
const push = JSON.parse(await Bun.file(`${process.argv[4]}/phone/push.json`).text());
need(!push.devices["sams-iphone"] && push.devices["other-phone"], "only its own push address is gone");
need(!c.gone() && (await c.call("machine.ping")).at > 0, "another phone on the same server stays connected");
need((await c.call("machine.leave", { device: 7 })).left && (await c.call("machine.leave", {})).key === false, "leaving twice or with a wrong device is calm");
console.log("All good");
process.exit(0);
