import { mkdirSync, rmSync } from "fs";

const engine = process.env.VOUY_ENGINE ?? "vouy";
const [port, modelPort] = [Number(process.env.PORT ?? 7405), Number(process.env.MODEL_PORT ?? 8405)];
const root = `/tmp/vouy-smoke-sims-${port}`;
rmSync(root, { recursive: true, force: true });
const work = `${root}/work`;
mkdirSync(work, { recursive: true });

const fail = (why: string): never => { console.error("FAILED:", why); stop(); process.exit(1); };
const need = (ok: unknown, why: string) => { if (!ok) fail(why); console.log("ok", why); };
const nap = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
setTimeout(() => fail("took over two minutes"), 120_000);

const model = Bun.spawn(["python3", `${import.meta.dir}/smoke_model.py`, String(modelPort), `${root}/model.log`], { stdout: "ignore", stderr: "ignore" });
const server = Bun.spawn([`${import.meta.dir}/target/debug/vouy-server`], {
  env: { ...process.env, VOUY_DATA: `${root}/data`, VOUY_WORK: work, VOUY_LISTEN: `127.0.0.1:${port}`, VOUY_HOST: "127.0.0.1", VOUY_NO_WIZARD: "1", VOUY_ENGINE: engine, VOUY_PROVIDER_URL: `http://127.0.0.1:${modelPort}/v1`, VOUY_PROVIDER_KEY: "test", VOUY_MODEL: "fake-1", ...(process.getuid?.() === 0 ? { VOUY_USER: "0" } : {}) },
  stdout: "pipe", stderr: "pipe",
});
function stop() { try { server.kill(); } catch {} try { model.kill(); } catch {} }
let said = "";
const reader = server.stdout.getReader();
while (!said.includes("vouy://")) { const { value, done } = await reader.read(); if (done) fail("the server did not start"); said += new TextDecoder().decode(value); }
const link = new URL(said.match(/vouy:\/\/\S+/)![0].replace("vouy://", "https://"));

const open = async (hello: object) => {
  const ws = new WebSocket(`wss://${link.host}/`, { tls: { rejectUnauthorized: false } } as any);
  const all: any[] = [];
  ws.onmessage = (m) => { all.push(JSON.parse(String(m.data))); };
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("no connection")); });
  ws.send(JSON.stringify(hello));
  const find = async (ok: (v: any) => unknown, what: string): Promise<any> => {
    for (let i = 0; i < 2400; i++) { const v = all.find(ok); if (v) return v; await nap(25); }
    return fail(`never came: ${what} ${JSON.stringify(all).slice(-600)}`);
  };
  let id = 0;
  const call = async (op: string, more: object = {}) => { const mine = ++id; ws.send(JSON.stringify({ id: mine, op, ...more })); const v = await find((v) => v.id === mine, op); return v.error ? { error: v.error } : v.ok; };
  return { ws, all, find, call };
};
const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-sims" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
const a = await open({ do: "hub", key, v: 1 });
await a.find((v) => "ok" in v, "hello");

const mac = process.platform === "darwin";
const list = await a.call("sims.list");
need(typeof list.machine === "string" && Array.isArray(list.sims), "the list names the computer");
if (!mac) {
  need(list.note?.startsWith("iPhone simulators need a Mac"), `on Linux the note says a Mac is needed: ${list.note}`);
  need(list.sims.every((s: any) => s.kind === "android"), "no iPhone simulators are listed off a Mac");
  need((await a.call("sims.shot", { sim: "ios:6F1C0000-0000-0000-0000-000000000000" })).error?.includes("Mac"), "an iPhone picture asks for a Mac");
} else {
  console.log("   simulators:", JSON.stringify(list.sims));
}
need((await a.call("sims.tap", { sim: "ios:--help", x: 0.5, y: 0.5 })).error === "That simulator is not known.", "a made-up id is refused");
need((await a.call("sims.swipe", { sim: "ios:--help", x: 0.5, y: 0.8, x2: 0.5, y2: 0.2 })).error === "That simulator is not known.", "a swipe on a made-up id is refused");
need((await a.call("sims.rotate", { sim: "android:emulator-5554", turn: "sideways" })).error === "Turn it up, left, right or down.", "only real turns are taken");
if (!mac) {
  need((await a.call("sims.rotate", { sim: "ios:6F1C0000-0000-0000-0000-000000000000", turn: "left" })).error?.includes("Mac"), "turning an iPhone simulator asks for a Mac");
  need((await a.call("sims.swipe", { sim: "ios:6F1C0000-0000-0000-0000-000000000000", x: 0.5, y: 0.8, x2: 0.5, y2: 0.2 })).error, "a swipe on an iPhone simulator off a Mac says why not");
}
mkdirSync(`${work}/umbrella/ios`, { recursive: true });
need((await a.call("sims.watch", { sim: "android:emulator-5554", seconds: 0, cwd: "/etc" })).error, "a simulator can only be tied to a project");
need((await a.call("sims.watch", { sim: "android:emulator-5554", seconds: 0, cwd: `${work}/umbrella/ios` })).watching === 0, "a simulator is tied to the project it was opened from");
need((await a.call("sims.list")).sims.every((s: any) => "project" in s && "cwd" in s), "every row says its project, or null");
need((await a.call("sims.watch", { sim: "android:emulator-5554", seconds: 0 })).watching === 0, "watching can be stopped");
need((await a.call("sims.open", { sim: "android:emulator-5554", url: "javascript:alert(1)" })).error, "only web addresses open");
const phone = list.sims.find((s: any) => s.on);
if (phone) {
  const shot = await a.call("sims.shot", { sim: phone.id });
  need(shot.image && shot.width > 0, "a running simulator sends its screen");
  await a.call("sims.watch", { sim: phone.id, seconds: 2 });
  const told = await a.find((v: any) => v.news === "sims" && v.sim === phone.id, "a new picture is told");
  need(!told.image && told.at > 0, "the news is small and carries no picture");
  need((await a.call("sims.shot", { sim: phone.id })).image, "the told picture is fetched with sims.shot");
}

console.log("all sims checks passed");
stop();
process.exit(0);
