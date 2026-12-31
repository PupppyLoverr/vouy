const link = new URL(process.argv[2]!.replace("vouy://", "https://"));

const fail = (why: string): never => { console.error("FAILED:", why); process.exit(1); };
const need = (ok: unknown, why: string) => { if (!ok) fail(why); console.log("ok", why); };
const nap = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
setTimeout(() => fail("took over two minutes"), 120_000);
const open = async (hello: object) => {
  const ws = new WebSocket(`wss://${link.host}/`, { tls: { rejectUnauthorized: false } } as any);
  const all: any[] = [];
  ws.onmessage = (m) => { all.push(JSON.parse(String(m.data))); };
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("no connection")); });
  ws.send(JSON.stringify(hello));
  const find = async (ok: (v: any) => unknown, what: string): Promise<any> => {
    for (let i = 0; i < 2400; i++) { const v = all.find(ok); if (v) return v; await nap(25); }
    return fail(`never came: ${what}\n${JSON.stringify(all).slice(-1500)}`);
  };
  let id = 0;
  const call = async (op: string, more: object = {}) => {
    const mine = ++id;
    ws.send(JSON.stringify({ id: mine, op, ...more }));
    const v = await find((v) => v.id === mine, op);
    return v.error ? { error: v.error } : v.ok;
  };
  return { ws, all, find, call };
};
const crypto = require("crypto");
const posts: any[] = [];
Bun.serve({ port: Number(process.env.RELAY_PORT ?? 9414), hostname: "127.0.0.1", async fetch(req) {
  const body: any = await req.json();
  posts.push(body);
  if (String(body.token).startsWith("dead")) return Response.json({ ok: false, error: "this phone no longer takes notifications" }, { status: 410 });
  return Response.json({ ok: true });
} });
const pair_keys = crypto.generateKeyPairSync("x25519");
const mine = pair_keys.publicKey.export({ format: "der", type: "spki" }).subarray(-32);
const openBox = (p: any) => {
  const epk = Buffer.from(p.epk, "base64");
  const them = crypto.createPublicKey({ key: Buffer.concat([Buffer.from("302a300506032b656e032100", "hex"), epk]), format: "der", type: "spki" });
  const secret = crypto.diffieHellman({ privateKey: pair_keys.privateKey, publicKey: them });
  const key = Buffer.from(crypto.hkdfSync("sha256", secret, Buffer.concat([epk, mine]), "vouy push v1", 32));
  const box = Buffer.from(p.box, "base64");
  const d = crypto.createDecipheriv("aes-256-gcm", key, Buffer.from(p.n, "base64"));
  d.setAuthTag(box.subarray(-16));
  return JSON.parse(Buffer.concat([d.update(box.subarray(0, -16)), d.final()]).toString());
};
const post = async (ok: (p: any) => unknown, what: string) => {
  for (let i = 0; i < 1200; i++) { const p = posts.find(ok); if (p) return p; await nap(50); }
  return fail(`the relay never got: ${what}`);
};

const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-push" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
const p = await open({ do: "hub", key, v: 1 });
await p.find((v) => "ok" in v, "hello");
const device = "phone-smoke";
const token = "ab".repeat(32);

need((await p.call("push.get", { device })).relay === true, "the server knows its relay");
const reg = await p.call("push.register", { device, token, key: mine.toString("base64"), env: "sandbox", topic: "uy.vo.mobile", tz: 0, name: "Smoke phone", server: "office" });
need(reg.registered && reg.alerts.ask === true, "a phone registers its push address and key");
need((await p.call("push.register", { device, token, key: "short" })).error, "a bad phone key is refused");
const set = await p.call("push.set", { device, alerts: { tides: "all", quiet: { on: false, from: 1320, to: 420 } } });
need(set.alerts.tides === "all", "choices are saved");
need((await p.call("push.set", { device, alerts: { tides: "loud" } })).error, "a choice that isn't offered is refused");

need((await p.call("push.test", { device })).sent, "a test message is sent");
const test = await post((x) => x.token === token, "the test");
need(test.env === "sandbox" && test.type === "alert" && test.payload.aps["mutable-content"] === 1, "it goes to the relay in Apple's shape");
need(openBox(test.payload).title === "Notifications work", "only the phone's key opens it");
need(openBox(test.payload).server === "office", "the message names the server it came from");

const lost = "cd".repeat(32);
const pair2 = await open({ do: "pair", code: new URL(process.argv[4]!.replace("vouy://", "https://")).searchParams.get("code"), name: "smoke-lost" });
const key2 = (await pair2.find((v) => v.key || v.error, "a second key")).key;
const r = await open({ do: "hub", key: key2, v: 1 });
await r.find((v) => "ok" in v, "hello");
need((await r.call("push.register", { device: "lost-phone", token: lost, key: mine.toString("base64") })).registered, "a second phone registers");
const gone = (await p.call("machine.devices")).items.find((d: any) => d.name === "smoke-lost");
need(gone && (await p.call("machine.remove", { device: gone.id })).removed === "smoke-lost", "the second phone is removed");

const folders = await p.call("folders");
const q = await open({ do: "hub", key, v: 1 });
await q.find((v) => "ok" in v, "hello");
const { run } = await q.call("new", { cwd: `${folders.work}/aurora` });
q.ws.close();
const live = "ef".repeat(32);
need(!(await p.call("push.activity", { device, run, token: live })).error, "a Live Activity is followed");
await nap(800);
posts.length = 0;
await p.call("prompt", { run, key: "x1", prompt: [{ type: "text", text: "RUN:echo PUSHED-$((40+2)):END" }] });
const askPost = await post((x) => x.token === token && openBox(x.payload).kind === "ask", "an ask");
need(!JSON.stringify(askPost).includes("PUSHED"), "the relay sees no command");
if (process.argv[3]) require("fs").writeFileSync(process.argv[3], JSON.stringify(askPost));
const ask = openBox(askPost.payload);
const act = await post((x) => x.token === live && x.type === "liveactivity", "a Live Activity update");
const state = openBox(act.payload.aps["content-state"]);
need(state.server === "office" && "doing" in state && state.title !== undefined && state.since > 0, `the Live Activity names its server and what the task does: ${JSON.stringify(state)}`);
need(ask.title.endsWith("needs you") && ask.body.startsWith("Run echo PUSHED") && ask.run === run && ask.options.length > 1, "an ask while nobody watches reaches the phone with its choices");
need(askPost.payload.aps.category === "ASK" && askPost.priority === 10, "it can be answered from the lock screen");
await nap(5200);
const allow = ask.options.find((o: any) => o.kind === "allow_once");
need((await p.call("answer", { run, ask: ask.ask, option: allow.id })).gone === false, "the ask can be answered with what the push held");
const donePost = await post((x) => x.token === token && openBox(x.payload).kind === "done", "a done");
need(openBox(donePost.payload).body.includes("aurora"), "the end of the task reaches the phone");
need(!posts.some((x) => x.token === lost), "a removed phone gets no more notifications");

await p.call("push.set", { device, alerts: { hide: true } });
await nap(100);
posts.length = 0;
await p.call("push.test", { device });
const hidden = openBox((await post((x) => x.token === token, "a hidden test")).payload);
need(hidden.title === "Vouy needs you" && !hidden.run && hidden.server === "office", "hide details keeps even the sealed text bare, but names the server");

await p.call("push.register", { device: "old-phone", token: "dead" + "cd".repeat(30), key: mine.toString("base64") });
need(String((await p.call("push.test", { device: "old-phone" })).error).includes("no longer valid"), "a phone Apple forgot is told");
need((await p.call("push.get", { device: "old-phone" })).registered === false, "and the server forgets it");
need(!(await p.call("push.forget", { device })).error && (await p.call("push.get", { device })).registered === false, "a phone can stop notifications");
console.log("All good");
process.exit(0);
