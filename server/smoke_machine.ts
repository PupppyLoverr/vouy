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
  return p;
};
const a = await join(link, "Sam's iPhone");
const b = await join(link2, "Sam's iPad");
const info = await a.call("machine.info");
need(info.name === "Office Mac mini" && info.address === "127.0.0.1:7402", "name and address");
need(/^\d+\.\d+\.\d+/.test(info.version) && info.server, `versions (${info.version}, server ${info.server})`);
need(info.latest === "0.0.21" && info.update_ready === true, "a newer version is ready");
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
const up = await a.call("machine.update");
need(up.status || up.error, `update answers (${up.error ?? up.status})`);
console.log("All good");
process.exit(0);
