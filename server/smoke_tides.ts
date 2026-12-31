const link = new URL(process.argv[2]!.replace("vouy://", "https://"));
const [home, engine, log] = process.argv.slice(3);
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
const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-tides" });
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

let t0 = performance.now();
let list = await call("tides.list");
need(Array.isArray(list.tides) && performance.now() - t0 < 1000, `tides.list answers (${Math.round(performance.now() - t0)} ms)`);
need(list.runner === "desktop", "while the desktop holds the lock the server leaves the Tides to it");

const made = await call("tides.new", { name: "Morning check", prompt: "Check the open pull requests", repeat: "weekdays", at: "09:00", project: "aurora", access: "read", notify: true });
need(made.tide?.id === "tide-1" && made.tide.when === "Weekdays at 9:00" && made.tide.project === "aurora", "a weekday Tide is made");
need((await call("tides.new", { prompt: "x", project: "../.." })).error === "That folder is not in your projects.", "a folder outside the projects is refused");
const edited = await call("tides.edit", { tide: "tide-1", repeat: "days", days: [1, 3, 5], at: "07:30", access: "edit" });
need(edited.tide.when === "Mon, Wed and Fri at 7:30" && edited.tide.allowed === "Can edit files", "a Tide is changed");
const every = await call("tides.new", { prompt: "Look for new bugs", repeat: "every", every: 7200 });
need(every.tide.when === "Every 2 hours", "every N hours works");
need((await call("tides.set", { tide: every.tide.id, on: false })).tide.on === false, "a Tide is turned off");
const heard = await call("tides.ask", { text: "every weekday at 9 tell me what changed in aurora", project: "aurora" });
need(heard.heard === "Weekdays at 9:00" && heard.tide.prompt === "Tell me what changed in aurora", "plain words become a Tide");
need((await call("tides.delete", { tide: heard.tide.id })).error === undefined, "a Tide is deleted");
const many = await Promise.all([1, 2, 3, 4, 5, 6].map((n) => call("tides.new", { prompt: `Same time ${n}`, repeat: "weekdays", at: "09:00" })));
const kept6 = (await call("tides.list")).tides.filter((t: any) => t.prompt?.startsWith("Same time"));
need(new Set(many.map((m: any) => m.tide?.id)).size === 6 && kept6.length === 6, `six Tides made at once are all kept (${kept6.length})`);
for (const m of many) await call("tides.delete", { tide: m.tide.id });

need((await call("knows.memory_add", { text: "Sam likes short answers" })).item, "something to remember is saved");
const add = Bun.spawnSync([engine!, "tides", "add", "Say hello", "--name", "Desk tide", "--every", "30s", "--folder", path], { env: { ...process.env, HOME: home } });
need(add.exitCode === 0, "the desktop's own command adds a Tide to the same file");
list = await call("tides.list");
const desk = list.tides.find((t: any) => t.name === "Desk tide");
need(desk && desk.when === "Every 30 seconds" && desk.project === "aurora", "the phone lists the desktop's Tide");
await nap(31_000);
list = await call("tides.list");
need(!list.runs.some((r: any) => r.tide === desk.id), "a due Tide does not run here while the desktop holds the lock");

await find((v) => v.news === "tides" && v.done?.tide === desk.id, "the Tide ran once the desktop let go", 2400);
list = await call("tides.list");
need(list.runner === "server", "the server took over the timer");
const ran = list.runs.find((r: any) => r.tide === desk.id);
need((await Bun.file(`${log}.sys`).text()).trim().split("\n").pop()!.includes("Sam likes short answers"), "a Tide is told what to remember");
need(ran && ran.state === "ok" && ran.by === "server" && typeof ran.seconds === "number" && ran.session, "the run shows its state, time and length");
const kept = (await call("list")).sessions.find((s: any) => s.session === ran.session);
need(kept?.from === "tide" && kept.state === "idle", "its chat is in the task list, marked as a Tide");
need(all.some((v) => v.list?.session === ran.session && v.list.state === "working" && v.list.from === "tide"), "the phone saw it start");
const json = JSON.parse(await Bun.file(`${home}/.vouy/monitors/tides.json`).text());
const raw = json.monitors.find((m: any) => m.id === desk.id);
need(raw.last_status === "ok" && raw.last_session === ran.session && raw.next_run_ms > Date.now(), "the desktop file has the result and the next time");
need(json.monitors.find((m: any) => m.id === "tide-1").every === "mon,wed,fri 07:30", "some days are kept in the same file");

need((await call("tides.edit", { tide: "tide-1", prompt: "Check the open pull requests SLOW" })).tide.prompt.endsWith("SLOW"), "the prompt is changed");
const runNow = await call("tides.run", { tide: "tide-1" });
need(runNow.run?.state === "running", "run now starts it");
need((await call("tides.run", { tide: "tide-1" })).error === "This Tide is running now.", "it can't run twice at once");
const busy = await find((v) => v.list?.from === "tide" && v.list.state === "working" && v.list.title === "Morning check", "the running Tide in the task list");
need((await call("open", { session: busy.list.session, cwd: path })).error, "a task a Tide is running can't be opened a second time");
await find((v) => v.news === "tides" && v.done?.tide === "tide-1", "run now finished");
list = await call("tides.list");
need(list.runs.filter((r: any) => r.tide === desk.id).length >= 1 && list.runs[0].state !== "running", "the history is newest first");
const lines = (await Bun.file(process.argv[5]!).text()).split("\n").filter((l) => l.includes("Check the open pull requests"));
need(lines.length >= 1, "the real engine sent the Tide's prompt to the model");
const before = JSON.parse(await Bun.file(`${home}/.vouy/tides-runs.json`).text()).runs.filter((r: any) => r.tide === desk.id).length;
ws.close();
await nap(45_000);
const after = JSON.parse(await Bun.file(`${home}/.vouy/tides-runs.json`).text()).runs.filter((r: any) => r.tide === desk.id && r.state === "ok").length;
need(after > before, `the server ran the Tide on time with no phone connected (${before} runs, then ${after})`);
console.log("all tides checks passed");
process.exit(0);
