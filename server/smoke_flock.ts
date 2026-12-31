const link = new URL(process.argv[2]!.replace("vouy://", "https://"));
const home = process.argv[3]!;
const fail = (why: string): never => { console.error("FAILED:", why); process.exit(1); };
const need = (ok: unknown, why: string) => { if (!ok) fail(why); console.log("ok", why); };
const nap = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
setTimeout(() => fail("took over four minutes"), 240_000);

const open = async (hello: object) => {
  const ws = new WebSocket(`wss://${link.host}/`, { tls: { rejectUnauthorized: false } } as any);
  const all: any[] = [];
  ws.onmessage = (m) => { all.push(JSON.parse(String(m.data))); };
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("no connection")); });
  ws.send(JSON.stringify(hello));
  return { ws, all };
};
const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-flock" });
let all = pair.all;
const find = async (ok: (v: any) => unknown, what: string, wait = 1200): Promise<any> => {
  for (let i = 0; i < wait; i++) { const v = all.find(ok); if (v) return v; await nap(50); }
  return fail(`never came: ${what}\n${JSON.stringify(all).slice(-1500)}`);
};
const { key } = await find((v) => v.key || v.error, "a key");
need(key, "paired");
const hub = await open({ do: "hub", key, v: 1 });
all = hub.all;
const ws = hub.ws;
await find((v) => "ok" in v && !v.id, "hello");
let id = 0;
const call = async (op: string, more: object = {}) => {
  const mine = ++id;
  ws.send(JSON.stringify({ id: mine, op, ...more }));
  const v = await find((v) => v.id === mine, op);
  return v.error ? { error: v.error } : v.ok;
};
const { path } = await call("new_folder", { name: "aurora" });
if (typeof path !== "string" || !path) fail("the new folder has no path");
const git = (...a: string[]) => { const r = Bun.spawnSync(["git", "-c", "user.name=t", "-c", "user.email=t@t", ...a], { cwd: path }); if (r.exitCode !== 0) fail(`git ${a.join(" ")}: ${r.stderr}`); return String(r.stdout); };
git("init", "-q", "-b", "main");
await Bun.write(`${path}/readme.md`, "Aurora\n");
git("add", "-A");
git("commit", "-q", "-m", "start");
const wait = async (ok: () => Promise<unknown>, what: string, tries = 300) => {
  for (let i = 0; i < tries; i++) { if (await ok()) return; await nap(300); }
  fail(`never happened: ${what}`);
};

need((await call("flock.start", { goal: "", project: "aurora" })).error === "A Flock needs a goal.", "a Flock needs a goal");
need((await call("flock.start", { goal: "x", project: "aurora", models: ["a", "b", "c", "d", "e", "f", "g"] })).error === "Pick between one and six models.", "at most six models");
const f = await call("flock.start", { goal: "Add the release notes. RUN:echo flock > notes.txt:END", project: "aurora", lead: "", models: ["fake-1", ""] });
need(f.id && f.status === "planning" && f.parts.length === 2 && f.git === true, "a Flock starts with its parts");
await find((v) => v.news === "flock" && v.id === f.id, "news about the Flock");
await wait(async () => (await call("flock.get", { flock: f.id })).status === "ready", "every part is done and the result is written");
let got = await call("flock.get", { flock: f.id });
need(got.parts.every((p: any) => p.state === "done" && p.files === 1 && p.session), "each part did its work in its own copy");
need(got.board.length >= 3 && got.board.some((b: any) => b.from === "lead" && b.text.startsWith("The plan")), "the board shows the plan and the parts");
need(got.result?.text && got.result.files.join() === "notes.txt" && got.merge.can === true, "the result is ready to merge");
need(!(await Bun.file(`${path}/notes.txt`).exists()), "nothing touched the project before the merge");
const said = await call("flock.say", { flock: f.id, text: "@all thanks" });
need(said.seq > 0, "the person can tell the Flock something");
const m = await call("flock.merge", { flock: f.id });
need(m.merged?.length === 2 && m.files === 1 && m.flock.status === "merged", "the parts are merged");
need((await Bun.file(`${path}/notes.txt`).text()) === "flock\n", "the merged change is in the project");
need(!git("branch", "--list", "flock/*").trim(), "the copies are gone after the merge");
const desk = JSON.parse(await Bun.file(`${home}/.vouy/flocks.json`).text());
need(desk.version === 1 && desk.sessions[0].id === f.id && desk.sessions[0].status === "done" && desk.sessions[0].members.length === 3, "it is saved in the desktop's flocks.json");

const s = await call("flock.start", { goal: "SLOW think hard", project: "aurora", models: ["", ""] });
await wait(async () => (await call("flock.get", { flock: s.id })).status === "running", "the second Flock runs");
await nap(1000);
const stopped = await call("flock.stop", { flock: s.id });
need(stopped.status === "stopped" && stopped.parts.every((p: any) => p.state !== "working"), "stop ends every part");
need(stopped.merge.can === false, "a stopped Flock can't be merged");
await nap(6000);
need((await call("flock.get", { flock: s.id })).status === "stopped", "it stays stopped");
const list = await call("flock.list");
need(list.flocks.length === 2 && list.flocks[0].id === s.id, `the Flocks are listed newest first ${JSON.stringify(list.flocks)}`);
need((await call("flock.delete", { flock: s.id })).error === undefined && (await call("flock.list")).flocks.length === 1, "a stopped Flock is deleted");
need((await call("flock.get", { flock: "flock-nope" })).error === "That Flock isn't there anymore.", "an unknown Flock is refused");
console.log("all flock checks passed");
process.exit(0);
