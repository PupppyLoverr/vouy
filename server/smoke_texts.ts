const link = new URL(process.argv[2]!.replace("vouy://", "https://"));
const home = process.argv[3]!;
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
const TOKEN = "123456:SMOKE-token_x";
const sent: any[] = [];
const queue: any[] = [];
let next = 1;
Bun.serve({ port: Number(process.env.TELEGRAM_PORT ?? 9404), hostname: "127.0.0.1", async fetch(req) {
  const [, bot, method] = new URL(req.url).pathname.split("/");
  if (bot !== `bot${TOKEN}`) return Response.json({ ok: false, description: "Unauthorized" }, { status: 401 });
  const body: any = await req.json().catch(() => ({}));
  if (method === "getMe") return Response.json({ ok: true, result: { username: "smoke_vouy_bot" } });
  if (method === "sendMessage") sent.push(body);
  if (method === "getUpdates") {
    for (let i = 0; i < 20 && !queue.length; i++) await nap(50);
    const out = queue.filter((u) => u.update_id >= (body.offset ?? 0));
    queue.length = 0;
    return Response.json({ ok: true, result: out });
  }
  return Response.json({ ok: true, result: true });
} });
const text = (from: number, t: string) => queue.push({ update_id: next++, message: { chat: { type: "private", id: from }, from: { id: from, is_bot: false, first_name: "Noor" }, date: Math.floor(Date.now() / 1000), text: t } });
const reply = async (to: number, has: string, what: string) => {
  for (let i = 0; i < 1200; i++) { const m = sent.find((m) => m.chat_id === to && String(m.text).includes(has)); if (m) return m; await nap(50); }
  return fail(`no reply: ${what} ${JSON.stringify(sent)}`);
};

const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-texts" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
const p = await open({ do: "hub", key, v: 1 });
await p.find((v) => "ok" in v, "hello");

const start = await p.call("texts.get");
const bridge = (g: any, id: string) => g.bridges.find((b: any) => b.id === id);
need(!bridge(start, "telegram").on && bridge(start, "telegram").ready, "Telegram can be turned on");
need(!bridge(start, "imessage").ready && bridge(start, "imessage").why.includes("Mac") && bridge(start, "email").why, "iMessage and email say plainly why not");
need((await p.call("texts.telegram_on", { token: "not a token" })).error, "a token that looks wrong is refused");
need(String((await p.call("texts.telegram_on", { token: "999:nope" })).error).includes("turned down"), "Telegram's no is passed on");
const on = await p.call("texts.telegram_on", { token: TOKEN });
need(on.bot === "smoke_vouy_bot" && /^\d{6}$/.test(on.code), "a good token turns the bot on with a pairing code");
const saved = JSON.parse(require("fs").readFileSync(`${home}/.vouy/telegram.json`, "utf8"));
need(saved.token === TOKEN && saved.enabled === true && "allow_all" in saved && "models" in saved, "it is saved the way the desktop keeps it");
need(!JSON.stringify(await p.call("texts.get")).includes(TOKEN), "the token never comes back");

text(45, `/start ${on.code}`);
await reply(45, "You're in", "pairing");
await p.find((v) => v.news === "texts", "news after pairing");
const after = bridge(await p.call("texts.get"), "telegram");
need(after.senders === 1 && after.code === null && after.sub === "Only you can use the bot", "the first sender pairs and the code is used up");
text(46, "hello there");
need(!(await p.call("texts.may", { commands: "checked" })).error, "what texts may do can be set");
need((await p.call("texts.use", { project: "site" })).project === "site", "the project for texts can be picked");
text(45, "/projects");
await reply(45, "site (now)", "projects");
text(45, "say hi please");
const done = await reply(45, "hello", "a task's answer");
need(done && !sent.some((m) => m.chat_id === 46), "a task runs from a text and a stranger gets nothing");
const answers = () => sent.filter((m) => m.chat_id === 45 && String(m.text).includes("hello")).length;
const before = answers();
text(45, "first task please");
text(45, "second task please");
await reply(45, "Got it. I'll start once the task before it is done.", "a second task waits its turn");
for (let i = 0; i < 1200 && answers() < before + 2; i++) await nap(50);
need(answers() === before + 2, "both queued tasks get their answer");
const more = await p.call("texts.pair");
for (let i = 0; i < 5; i++) text(47, `/start ${String(i).padStart(6, "0")}`);
text(47, `/start ${more.code}`);
await nap(1500);
need(!sent.some((m) => m.chat_id === 47), "guessing the pairing code stops after five tries");
text(48, `/start ${more.code}`);
await reply(48, "You're in", "the right person still pairs");
need((await p.call("texts.telegram_off")).error === undefined && !bridge(await p.call("texts.get"), "telegram").on, "the bot can be turned off");
need((await p.call("texts.imessage_on")).error, "iMessage can't be turned on here");
console.log("All good");
process.exit(0);
