import { mkdirSync, rmSync, writeFileSync } from "fs";
import tls from "tls";

const engine = process.env.VOUY_ENGINE ?? "/tmp/claude-0/s/329989476988/scratchpad/engine/bin/vouy";
const [port, modelPort] = [Number(process.env.PORT ?? 7405), Number(process.env.MODEL_PORT ?? 8405)];
const [inside, outside] = [port + 1361, port + 1362];
const root = `/tmp/vouy-smoke-sites-${port}`;
rmSync(root, { recursive: true, force: true });
const work = `${root}/work`;
mkdirSync(`${work}/aurora`, { recursive: true });
mkdirSync(`${root}/outside`, { recursive: true });
writeFileSync(`${work}/aurora/index.html`, "<html><head><title>Aurora preview</title></head><body>Hello from aurora</body></html>");

const fail = (why: string): never => { console.error("FAILED:", why); stop(); process.exit(1); };
const need = (ok: unknown, why: string) => { if (!ok) fail(why); console.log("ok", why); };
const nap = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
setTimeout(() => fail("took over two minutes"), 120_000);

const serve = (dir: string, p: number) => Bun.spawn(["python3", "-m", "http.server", String(p), "--bind", "127.0.0.1"], { cwd: dir, stdout: "ignore", stderr: "ignore" });
const sites = [serve(`${work}/aurora`, inside), serve(`${root}/outside`, outside)];
const model = Bun.spawn(["python3", `${import.meta.dir}/smoke_model.py`, String(modelPort), `${root}/model.log`], { stdout: "ignore", stderr: "ignore" });
const server = Bun.spawn([`${import.meta.dir}/target/debug/vouy-server`], {
  env: { ...process.env, VOUY_DATA: `${root}/data`, VOUY_WORK: work, VOUY_LISTEN: `127.0.0.1:${port}`, VOUY_HOST: "127.0.0.1", VOUY_NO_WIZARD: "1", VOUY_ENGINE: engine, VOUY_PROVIDER_URL: `http://127.0.0.1:${modelPort}/v1`, VOUY_PROVIDER_KEY: "test", VOUY_MODEL: "fake-1", ...(process.getuid?.() === 0 ? { VOUY_USER: "0" } : {}) },
  stdout: "pipe", stderr: "pipe",
});
function stop() { for (const p of [server, model, ...sites]) { try { p.kill(); } catch {} } }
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
    return fail(`never came: ${what}`);
  };
  let id = 0;
  const call = async (op: string, more: object = {}) => { const mine = ++id; ws.send(JSON.stringify({ id: mine, op, ...more })); const v = await find((v) => v.id === mine, op); return v.error ? { error: v.error } : v.ok; };
  return { ws, all, find, call };
};
const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-sites" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
const a = await open({ do: "hub", key, v: 1 });
await a.find((v) => "ok" in v, "hello");

let list: any;
for (let i = 0; i < 40 && !list?.sites?.length; i++) { list = await a.call("sites.list"); await nap(150); }
const site = list.sites.find((s: any) => s.port === inside);
need(site && site.project === "aurora" && site.title === "Aurora preview" && site.url === `localhost:${inside}` && site.command.startsWith("python3 -m http.server"), `a program in a project shows as a site ${JSON.stringify(list)}`);
need(!list.sites.some((s: any) => s.port === outside || s.port === port), "programs outside the work folder and the server itself are not listed");
need(list.proxy.user === "vouy", "the list says the proxy user");

const tunnel = (target: string, auth: string | null, then = "") => new Promise<string>((ok) => {
  const s = tls.connect({ host: "127.0.0.1", port, rejectUnauthorized: false }, () => {
    s.write(`CONNECT ${target} HTTP/1.1\r\nHost: ${target}\r\n${auth === null ? "" : `Proxy-Authorization: Basic ${Buffer.from(`vouy:${auth}`).toString("base64")}\r\n`}\r\n`);
  });
  let got = "", sent = false;
  s.on("data", (d) => {
    got += d.toString();
    if (!sent && got.startsWith("HTTP/1.1 200") && got.includes("\r\n\r\n") && then) { sent = true; s.write(then); }
  });
  s.on("close", () => ok(got));
  s.on("error", () => ok(got));
  setTimeout(() => { s.destroy(); ok(got); }, 4000);
});
const get = `GET / HTTP/1.1\r\nHost: localhost:${inside}\r\nConnection: close\r\n\r\n`;
const noKey = await tunnel(`localhost:${inside}`, null);
need(noKey.startsWith("HTTP/1.1 407") && noKey.includes('Proxy-Authenticate: Basic realm="Vouy"'), "no password gets 407");
need((await tunnel(`localhost:${inside}`, "wrong")).startsWith("HTTP/1.1 407"), "a wrong key gets 407");
const page = await tunnel(`localhost:${inside}`, key, get);
need(page.startsWith("HTTP/1.1 200 Connection Established") && page.includes("Hello from aurora"), "the site loads through the server");
const v6 = await tunnel(`127.0.0.1:${inside}`, key, get);
need(v6.includes("Hello from aurora"), "127.0.0.1 works too");
need((await tunnel(`localhost:${outside}`, key)).startsWith("HTTP/1.1 403"), "a port no project serves is refused");
need((await tunnel(`localhost:${port}`, key)).startsWith("HTTP/1.1 403"), "the server's own port is refused");
const far = await tunnel("example.com:443", key);
need(far.startsWith("HTTP/1.1 403") && far.includes("Only sites on this computer"), "other hosts are refused with a reason");
need((await tunnel("10.0.0.1:80", key)).startsWith("HTTP/1.1 403"), "other addresses are refused");
need((await a.call("sites.list")).sites.length === 1, "the phone line still works after the tunnels");

console.log("all sites checks passed");
stop();
process.exit(0);
