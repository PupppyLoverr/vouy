import { readFileSync, statSync, existsSync, realpathSync, rmSync } from "node:fs";
const link = new URL(process.argv[2]!.replace("vouy://", "https://"));
const [home, data, server] = [process.argv[3]!, process.argv[4]!, realpathSync(process.argv[5]!)];
const screen = !!process.env.DISPLAY;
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
  return { all, find, call };
};
const helper = (...args: string[]) => {
  const r = Bun.spawnSync([server, "screen", ...args], { env: { PATH: "/usr/bin:/bin", HOME: home, VOUY_DATA: data, ...(screen ? { DISPLAY: process.env.DISPLAY! } : {}) } });
  return { code: r.exitCode, out: r.stdout.toString().trim(), err: r.stderr.toString().trim() };
};
const state = `${data}/screen.json`;
const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-screen" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
const a = await open({ do: "hub", key, v: 1 });
await a.find((v) => "ok" in v, "hello");

const w = await a.call("screen.watch", { seconds: 90 });
need(w.watching === 60 && w.machine === "Office Mac mini" && w.click === false, "watching is held to a minute and names the computer");
if (screen) {
  await a.find((v) => v.news === "screen" && !v.error, "news of a new picture");
  const s = await a.call("screen.shot");
  const jpeg = Buffer.from(s.image ?? "", "base64");
  need(s.mime === "image/jpeg" && jpeg[0] === 0xff && jpeg[1] === 0xd8 && s.width === 1280 && s.height === 800, "the picture is a JPEG no wider than 1280");
  await nap(2500);
  need(a.all.filter((v) => v.news === "screen").length === 1, "a screen that stays the same sends no more news");
  const file = `${data}/look.jpg`;
  const l = helper("look", file);
  need(l.code === 0 && readFileSync(file)[0] === 0xff && l.out.includes("look.jpg"), "the helper saves a picture for the agent");
  rmSync(file);
} else {
  await a.find((v) => v.news === "screen" && v.error === "This server has no screen to look at.", "news that there is no screen");
  need((await a.call("screen.shot")).error === "This server has no screen to look at.", "without a screen it says so");
}
const before = helper("click", "0.5", "0.5");
need(before.code !== 0 && before.err === "Only looking. Ask the person to let you click.", "the helper may not click before it is let");
need(helper("type", "a", "b").err.startsWith("Use: screen look"), "the helper says how to use it");
const let_ = await a.call("screen.let", { click: true });
need(let_.click === true && let_.command === `${server} screen` && let_.how.includes(`${server} screen click 0.5 0.5`), "letting it click gives the agent the exact commands");
need((statSync(state).mode & 0o777) === 0o600 && JSON.parse(readFileSync(state, "utf8")).click === true, "the click state is private to the server");
const now = helper("click", "0.5", "0.5");
need(now.err === "This server can't click or type: it needs xdotool or ydotool.", "without xdotool the helper says what it needs");
need((await a.call("screen.watch", { seconds: 30 })).click === true, "a renewed watch keeps clicking");
const until = JSON.parse(readFileSync(state, "utf8")).until;
need(until <= Date.now() / 1000 + 31, "clicking ends with the watch");
const off = await a.call("screen.watch", { seconds: 0 });
need(off.watching === 0 && off.click === false && !existsSync(state), "stopping the watch stops clicking");
need(helper("double", "0.2", "0.2").err === "Only looking. Ask the person to let you click.", "after stopping the helper only looks");
need((await a.call("screen.let", { click: true })).error === "Show the screen first, then let it click.", "clicking needs someone watching");
need((await a.call("screen.let", {})).error === "Say true or false.", "let needs true or false");
need((await a.call("screen.watch", { seconds: 2 })).click === false, "a new watch starts only looking");
need((await a.call("screen.let", { click: true })).click === true, "clicking is let for a short watch");
await nap(3000);
need(helper("click", "0.5", "0.5").err === "Only looking. Ask the person to let you click.", "clicking ends when the watch was not renewed");
need((await a.call("screen.watch", { seconds: 30 })).click === false && !existsSync(state), "a later watch does not bring clicking back");
need(helper("click", "0.5", "0.5").err === "Only looking. Ask the person to let you click.", "after a lapse the helper only looks");
need((await a.call("screen.watch", { seconds: 0 })).click === false, "the watch stops");
need((await a.call("screen.peek")).error, "an unknown verb is refused");
need(!(await a.call("prefs.set", { key: "computer", value: false })).error, "the mouse and keyboard switch is turned off");
await nap(5200);
const refused = await a.call("screen.watch", { seconds: 30 });
need(refused.error === "Using the mouse and keyboard is off on this server. Turn it on in Settings, How Vouy works, Use the mouse and keyboard.", "with the switch off it says where to turn it on");
need(helper("look", `${data}/x.jpg`).err.startsWith("Using the mouse and keyboard is off"), "with the switch off the helper does not look");
need(!(await a.call("screen.watch", { seconds: 0 })).error, "stopping works even with the switch off");
await a.call("prefs.set", { key: "computer", value: true });
console.log("done");
process.exit(0);
