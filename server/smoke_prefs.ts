import { readFileSync } from "node:fs";
const link = new URL(process.argv[2]!.replace("vouy://", "https://"));
const home = process.argv[3]!;
const fail = (why: string): never => { console.error("FAILED:", why); process.exit(1); };
const need = (ok: unknown, why: string) => { if (!ok) fail(why); console.log("ok", why); };
const nap = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
const open = async (hello: object) => {
  const ws = new WebSocket(`wss://${link.host}/`, { tls: { rejectUnauthorized: false } } as any);
  const all: any[] = [];
  ws.onmessage = (m) => { all.push(JSON.parse(String(m.data))); };
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("no connection")); });
  ws.send(JSON.stringify(hello));
  const find = async (ok: (v: any) => unknown, what: string) => {
    for (let i = 0; i < 1200; i++) { const v = all.find(ok); if (v) return v; await nap(25); }
    return fail(`never came: ${what}`);
  };
  let id = 0;
  const call = async (op: string, more: object = {}) => {
    const mine = ++id;
    ws.send(JSON.stringify({ id: mine, op, ...more }));
    const v = await find((v) => v.id === mine, op);
    return v.error ? { error: v.error } : v.ok;
  };
  return { all, find, call, send: (v: object) => ws.send(JSON.stringify(v)), close: () => ws.close() };
};
const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-prefs" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
const a = await open({ do: "hub", key, v: 1 });
await a.find((v) => "ok" in v, "hello");
const p = await a.call("prefs.get");
need(p.ask_before && p.effort && p.helpers && p.shorten === true && p.can_set === true, "settings are read");
need(p.speech_title === "On Office Mac mini", "the speech model names this server");
for (const [k, v] of [["ask_before", "auto"], ["effort", "high"], ["shorten_at", 45], ["helpers", 16], ["keep_going", true], ["several", false], ["computer", false], ["picture", "openai/dall-e-3"], ["speech", "openai/tts-1"]] as const) {
  const r = await a.call("prefs.set", { key: k, value: v });
  need(!r.error && r[k] === v, `${k} is set`);
}
const s = JSON.parse(readFileSync(`${home}/.vouy/settings.json`, "utf8"));
need(s.permission_mode === "auto" && s.effort === "high" && s.auto_compact_percent === 45, "the engine's settings file has them");
const sql = Bun.spawnSync(["python3", "-c", `import sqlite3,sys;c=sqlite3.connect(sys.argv[1]);print(dict(c.execute("select key,value from prefs")))`, `${home}/.vouy/vouy.db`]).stdout.toString();
need(sql.includes("'max_concurrent_agents': '16'") && sql.includes("'agent_team': 'false'"), "the desktop's prefs have them");
need((await a.call("prefs.set", { key: "shorten", value: false })).error === "Vouy always shortens long chats. You can choose when.", "turning shortening off says why not");
need((await a.call("prefs.set", { key: "helpers", value: 7 })).error, "a value that isn't a choice is refused");
await a.call("prefs.set", { key: "effort", value: "auto" });
need(!("effort" in JSON.parse(readFileSync(`${home}/.vouy/settings.json`, "utf8"))), "auto effort clears the setting");
need(a.all.some((v) => v.news === "prefs"), "other phones hear about changes");
const pet0 = await a.call("pet.get");
need(pet0.computer === false && pet0.computers === 0, "the pet is not on a computer at first");
need((await a.call("pet.set", { computer: true })).computer === true, "the phone puts the pet on the computer");
need((await a.call("pet.set", {})).error === "Say on or off.", "a pet switch without on or off is refused");
const news = () => a.all.filter((v) => v.news === "pet").length;
let heard = news();
const desk = await open({ do: "pet", key });
need((await desk.find((v) => "ok" in v, "the desktop hello")).computer === true, "a desktop that connects hears the switch at once");
await a.find(() => news() > heard, "news that a computer came");
need((await a.call("pet.get")).computers === 1, "the phone knows a computer follows");
await a.call("pet.set", { computer: false });
await desk.find((v) => v.computer === false && !("ok" in v), "the change on the desktop");
need(true, "the desktop follows the phone at once");
heard = news();
desk.send({ computer: true });
await a.find(() => news() > heard, "news from the desktop");
need((await a.call("pet.get")).computer === true, "turning pets on at the desktop reaches the phone");
need(JSON.parse(readFileSync(`${home}/../pets.json`, "utf8")).owner.computer === true, "the server keeps the switch per person");
heard = news();
desk.close();
await a.find(() => news() > heard, "news that the computer left");
need((await a.call("pet.get")).computers === 0, "the phone knows when no computer follows");
console.log("All good");
process.exit(0);
