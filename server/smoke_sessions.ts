import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "fs";

const engine = process.env.VOUY_ENGINE ?? "vouy";
const [port, modelPort] = [Number(process.env.PORT ?? 7405), Number(process.env.MODEL_PORT ?? 8405)];
const root = `/tmp/vouy-smoke-sessions-${port}`;
rmSync(root, { recursive: true, force: true });
mkdirSync(`${root}/work`, { recursive: true });

const fail = (why: string): never => { console.error("FAILED:", why); stop(); process.exit(1); };
const need = (ok: unknown, why: string) => { if (!ok) fail(why); console.log("ok", why); };
const nap = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
setTimeout(() => fail("took over six minutes"), 360_000);

const text = (m: any) => typeof m?.content === "string" ? m.content : (m?.content ?? []).map((p: any) => p.text ?? "").join("");
const model = Bun.serve({
  port: modelPort,
  hostname: "127.0.0.1",
  async fetch(req) {
    if (!req.url.endsWith("/chat/completions")) return Response.json({ data: [{ id: "fake-1" }] });
    const r = await req.json();
    const last = r.messages[r.messages.length - 1];
    const words = text(last);
    const all = r.messages.map(text).join("\n");
    const names = (r.tools ?? []).map((t: any) => t.function.name);
    if (last.role === "tool" && words.includes("FAIL-AFTER")) return Response.json({ error: { message: "Bad request", type: "invalid_request_error" } }, { status: 400 });
    if (last.role === "user" && words.includes("FAIL-NOW")) return Response.json({ error: { message: "Cannot find module d3-scale", type: "invalid_request_error" } }, { status: 400 });
    const chunks: string[] = [];
    const ev = (delta: object, finish: string | null = null) => chunks.push(`data: ${JSON.stringify({ id: "x", object: "chat.completion.chunk", model: "fake-1", choices: [{ index: 0, delta, finish_reason: finish }] })}\n\n`);
    const call = (name: string, args: string) => { ev({ role: "assistant", tool_calls: [{ index: 0, id: `c${Date.now()}`, type: "function", function: { name, arguments: args } }] }); ev({}, "tool_calls"); };
    const ask = words.includes("Question:") ? words.split("Question:").pop()! : words;
    const tool = ask.match(/TOOL:([a-z_]+):([\s\S]*?):END/);
    const run = ask.match(/RUN:([\s\S]*?):END/);
    if (last.role === "user" && tool && names.includes(tool[1])) call(tool[1], tool[2]);
    else if (last.role === "user" && run && names.includes("shell")) call("shell", JSON.stringify({ command: run[1], yield_time_ms: 3000 }));
    else if (all.includes("This is a side chat") && last.role === "user") { ev({ role: "assistant", content: `SIDE: ${all.includes("What we decided") ? "I read the task" : "no task"}${all.includes("Sam likes tea") ? " and I remember" : ""}` }); ev({}, "stop"); }
    else { ev({ role: "assistant", content: "done: " + (last.role === "tool" ? words.slice(0, 300) : "hello") }); ev({}, "stop"); }
    chunks.push("data: [DONE]\n\n");
    return new Response(chunks.join(""), { headers: { "content-type": "text/event-stream" } });
  },
});

const server = Bun.spawn([`${import.meta.dir}/target/debug/vouy-server`], {
  env: { ...process.env, VOUY_DATA: `${root}/data`, VOUY_WORK: `${root}/work`, VOUY_LISTEN: `127.0.0.1:${port}`, VOUY_HOST: "127.0.0.1", VOUY_NO_WIZARD: "1", VOUY_ENGINE: engine, VOUY_PROVIDER_URL: `http://127.0.0.1:${modelPort}/v1`, VOUY_PROVIDER_KEY: "test", VOUY_MODEL: "fake-1", ...(process.getuid?.() === 0 ? { VOUY_USER: "0" } : {}) },
  stdout: "pipe", stderr: "pipe",
});
function stop() { try { server.kill(); } catch {} try { model.stop(true); } catch {} }
let said = "";
const reader = server.stdout.getReader();
while (!said.includes("vouy://")) { const { value, done } = await reader.read(); if (done) fail("the server did not start"); said += new TextDecoder().decode(value); }
await nap(300);
const link = new URL(said.match(/vouy:\/\/\S+/)![0].replace("vouy://", "https://"));

const open = async (hello: object) => {
  const ws = new WebSocket(`wss://${link.host}/`, { tls: { rejectUnauthorized: false } } as any);
  const all: any[] = [];
  ws.onmessage = (m) => { all.push(JSON.parse(String(m.data))); };
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("no connection")); });
  ws.send(JSON.stringify(hello));
  const find = async (ok: (v: any) => unknown, what: string, wait = 60_000): Promise<any> => {
    for (let i = 0; i < wait / 25; i++) { const v = all.find(ok); if (v) return v; await nap(25); }
    return fail(`never came: ${what}\n${JSON.stringify(all).slice(-1500)}`);
  };
  let id = 0;
  const call = async (op: string, more: object = {}, wait = 60_000) => {
    const mine = ++id;
    ws.send(JSON.stringify({ id: mine, op, ...more }));
    const v = await find((v) => v.id === mine, op, wait);
    return v.error ? { error: v.error } : v.ok;
  };
  return { ws, all, find, call };
};
const say = (t: string) => [{ type: "text", text: t }];

const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-sessions" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
const a = await open({ do: "hub", key, v: 1 });
await a.find((v) => "ok" in v, "hello");
const { path } = await a.call("new_folder", { name: "aurora" });
const { run, session } = await a.call("new", { cwd: path });
need(run && session, "a task starts");

const turn = async (words: string, answer?: (ask: any) => string) => {
  a.all.length = 0;
  await a.call("prompt", { run, key: `k${Math.random()}`, prompt: say(words) });
  if (answer) {
    const ask = await a.find((v) => v.ask && v.open, "an approval");
    const needs = await a.call("sessions.needs");
    const item = needs.items.find((i: any) => i.ask === ask.ask);
    need(item && item.run === run && item.project === "aurora" && item.choices.length > 1, `the inbox shows what waits (${item?.kind})`);
    const r = await a.call("answer", { run, ask: ask.ask, option: answer(item) });
    need(r.gone === false, "the answer is taken");
  }
  return a.find((v) => v.turn === "end", "the end of the turn", 120_000);
};

const doc = JSON.stringify({ path: "notes/decided.md", content: "# What we decided\n\nShip it\nToday\n" });
await turn(`TOOL:write_file:${doc}:END`, (i) => { need(i.kind === "ask" && i.code === "notes/decided.md", "a file change waits with its path"); return i.choices.find((c: any) => c.kind === "allow_once").id; });
need(existsSync(`${path}/notes/decided.md`), "the file was written");
need(a.all.some((v: any) => v.list?.session === session && v.list.doing === "Editing decided.md" && v.list.started > 1e9), "the list says what the task is doing");
let row = (await a.call("list")).sessions.find((s: any) => s.session === session);
need(row.project === "aurora" && row.files === 1 && row.added === 4 && row.removed === 0 && row.pinned === false && row.archived === false && row.started > 1e9 && row.why === null, `the list row says what the last turn changed ${JSON.stringify(row)}`);
await nap(800);
let hist = await a.call("sessions.history");
need(hist.items.some((h: any) => h.what === "allowed" && h.code === "notes/decided.md" && h.by === "smoke-sessions"), "history keeps what was allowed and by whom");
need(hist.items.some((h: any) => h.what === "finished" && h.files === 1 && h.text === "Finished, 1 file changed" && h.project === "aurora"), "history keeps the finished turn");
need((await a.call("sessions.history", { what: "denied" })).items.length === 0, "history can be filtered");
const pages = await a.call("sessions.pages");
need(pages.docs.some((d: any) => d.title === "What we decided" && d.by === "Vouy" && d.project === "aurora"), "pages show notes a task wrote");

const q = JSON.stringify({ questions: [{ question: "Keep the yearly toggle?", options: [{ label: "Keep it" }, { label: "Drop it" }] }] });
const end = await turn(`TOOL:ask_user_question:${q}:END`, (i) => { need(i.kind === "question" && i.what === "Keep the yearly toggle?" && i.reply === true, "a question waits with its choices"); return "__text__:Keep it but smaller"; });
need(a.all.some((v: any) => v.list?.session === session && v.list.question === true), "the list says a question waits");
need(JSON.stringify(a.all).includes("Keep it but smaller"), "a typed answer reaches the task");
await nap(800);
need((await a.call("sessions.history", { what: "answered" })).items[0]?.code === "Keep it but smaller", "history keeps the answer");

const plan = JSON.stringify({ plan: [{ step: "Read the card code", status: "completed" }, { step: "Add the spring", status: "in_progress" }, { step: "Check on a small screen", status: "pending" }] });
await turn(`TOOL:update_plan:${plan}:END`);
const p1 = await a.call("sessions.plan", { run });
need(p1.steps.length === 3 && p1.steps[1].status === "doing" && p1.steps[0].text === "Read the card code", `the plan shows the latest steps ${JSON.stringify(p1)}`);
need(Array.isArray(p1.helpers), "helpers come back as a list");

await turn("RUN:python3 -m http.server 8765 --bind 127.0.0.1:END", (i) => i.choices.find((c: any) => c.kind === "allow_once").id);
let prog: any;
for (let i = 0; i < 40 && !prog?.ports?.length; i++) { prog = (await a.call("sessions.plan", { run })).programs.find((p: any) => p.command.includes("http.server")); await nap(250); }
need(prog && prog.command === "python3 -m http.server 8765 --bind 127.0.0.1" && prog.ports.includes(8765) && prog.url === "localhost:8765", `a program the task started shows with its port ${JSON.stringify(prog)}`);
const sites = await a.call("sites.list");
need(sites.sites.some((s: any) => s.port === 8765 && s.project === "aurora"), "the program shows as a site");
need((await a.call("sessions.program_stop", { run, pid: 1 })).error, "a program that is not the task's can't be stopped");
need((await a.call("sessions.program_stop", { run, pid: prog.pid })).stopped, "the program can be stopped");
await nap(500);
need(!(await a.call("sessions.plan", { run })).programs.some((p: any) => p.pid === prog.pid), "it is gone after stopping");

const settingsPath = `${root}/data/home/.vouy/settings.json`;
const setMode = (mode: string) => writeFileSync(settingsPath, JSON.stringify({ ...JSON.parse(readFileSync(settingsPath, "utf8")), permission_mode: mode }, null, 2));
setMode("auto");
need((await a.call("knows.memory_add", { text: "Sam likes tea" })).item, "something to remember is saved");
const side = await a.call("sessions.side", { session, cwd: path, text: "what did we decide?" }, 150_000);
need(side.side && side.reply === "SIDE: I read the task and I remember", `a side chat answers having read the task and what to remember ${JSON.stringify(side)}`);
const write = JSON.stringify({ path: "side.txt", content: "no" });
const side2 = await a.call("sessions.side", { side: side.side, text: `TOOL:write_file:${write}:END` }, 150_000);
need(side2.side === side.side && !existsSync(`${path}/side.txt`), "a side chat can't change files");
need(!(await a.call("list")).sessions.some((s: any) => s.session === side.side), "a side chat is not a task in the list");
need(JSON.parse(readFileSync(settingsPath, "utf8")).permission_mode === "auto", "a side chat asks first without changing the saved permission mode");
setMode("ask");
need((await a.call("sessions.side_close", { side: side.side })) && true, "a side chat closes");
await nap(2500);
const index = readFileSync(`${root}/data/home/.vouy/sessions/v2/index.jsonl`, "utf8");
need(index.includes(`"op":"del"`) && index.includes(side.side), "a closed side chat leaves no task behind");

const sorry = await turn("RUN:echo Error: Cannot find module d3-scale FAIL-AFTER:END", (i) => i.choices.find((c: any) => c.kind === "allow_once").id);
need(sorry.error, `the end of a failed turn says why ${JSON.stringify(sorry)}`);
need(a.all.some((v: any) => v.list?.session === session && v.list.state === "failed"), "the list row turns to failed at once");
await nap(800);
let needs = await a.call("sessions.needs");
const failed = needs.items.find((i: any) => i.kind === "failed" && i.session === session);
need(failed && failed.why, `a failed turn shows in the inbox with why ${JSON.stringify(failed)}`);
row = (await a.call("list")).sessions.find((s: any) => s.session === session);
need(row.why, "the list row says why it failed");
need(failed.fix?.label === "Install it" && failed.fix.prompt.includes("d3-scale"), `a missing package offers to install it ${JSON.stringify(failed.fix)}`);
const git = (...args: string[]) => Bun.spawnSync(["git", "-c", "user.name=t", "-c", "user.email=t@t", ...args], { cwd: path });
git("init", "-q"); git("add", "."); git("commit", "-qm", "first");
writeFileSync(`${path}/todo.txt`, "// TODO: keep the place after login\n");
let t0 = Date.now();
const ideas = await a.call("sessions.ideas");
const took = Date.now() - t0;
const kinds = ideas.ideas.map((i: any) => i.kind);
need(kinds.includes("failed") && kinds.includes("changes") && kinds.includes("todo") && ideas.ideas.length <= 4, `ideas come from what the server knows: ${JSON.stringify(ideas.ideas.map((i: any) => [i.title, i.sub]))}`);
need(ideas.ideas.find((i: any) => i.kind === "todo").sub === "aurora, keep the place after login", "the TODO idea quotes the file");
t0 = Date.now();
await a.call("sessions.ideas");
need(took < 1500 && Date.now() - t0 < 300, `ideas are fast (${took} ms, then ${Date.now() - t0} ms from the cache)`);
await a.call("sessions.dismiss", { session });
need(!(await a.call("sessions.needs")).items.some((i: any) => i.kind === "failed"), "a failure can be dismissed");

const other = await open({ do: "hub", key, v: 1 });
await other.find((v) => "ok" in v, "hello");
need((await a.call("sessions.pin", { session, on: true })).pinned, "a task can be pinned");
await other.find((v) => v.list?.session === session && v.list.pinned === true && v.list.title, "a pin reaches the other phone as a row");
need((await a.call("sessions.archive", { session, on: true })).archived, "a task can be archived");
await other.find((v) => v.list?.session === session && v.list.archived === true, "an archive reaches the other phone as a row");
other.all.length = 0;
for (const n of [1, 2, 3, 4]) await a.call("files.write", { path: `aurora/burst-${n}.txt`, text: `${n}\n` });
await nap(2500);
const told = other.all.filter((v) => v.news === "git" && v.folder === "aurora").length;
need(told >= 1 && told <= 2 && other.all.some((v) => v.news === "files"), `many writes in a row give few pushes (${told})`);
row = (await a.call("list")).sessions.find((s: any) => s.session === session);
need(row.pinned && row.archived, "the list shows pins and archives");
const tasks = JSON.parse(readFileSync(`${root}/data/home/.vouy/tasks.json`, "utf8"));
need(tasks.pinned_threads.includes(session) && tasks.archived_threads.includes(session), "they are kept with the desktop's names");
const months = await a.call("sessions.archived");
need(months.months[0].label === "This month" && months.months[0].tasks[0].session === session, "the archive groups by month");
await a.call("sessions.archive", { sessions: [session], on: false });
need((await a.call("sessions.archived")).months.length === 0, "a task can be taken out of the archive");

const found = await a.call("sessions.search", { q: "yearly toggle" });
need(found.messages.some((m: any) => m.session === session && m.snippet.includes("yearly toggle")), "search finds words inside messages");
need((await a.call("sessions.search", { q: "x" })).error, "a one letter search is refused");
const at = Math.floor(Date.now() / 1000);
const did = await a.call("sessions.today", { from: at - 43200, to: at + 43200 });
need(did.tasks.some((t: any) => t.session === session && t.messages > 0), "what was done today lists the task that just ran");
const shared = await a.call("sessions.share", { session });
need(shared.text.includes("**You:**") && shared.text.includes("**Vouy:**") && !shared.cut, "a task can be shared as text");

const copy = await a.call("sessions.fork", { session }, 60_000);
need(copy.session && copy.session !== session && copy.cwd === path, "a task can be duplicated");
other.all.length = 0;
need(!(await a.call("rename", { session: copy.session, title: "Pricing copy" })).error, "a task can be renamed without opening it");
await other.find((v) => v.list?.session === copy.session && v.list.title === "Pricing copy", "the new name reaches the other phone");
need((await a.call("list")).sessions.find((s: any) => s.session === copy.session)?.title === "Pricing copy", "the list keeps the new name");
need((await a.call("rename", { session: copy.session, title: " " })).error, "an empty name is refused");
other.ws.close();
const branch = await a.call("sessions.fork", { session, turn: 1 }, 60_000);
need(branch.session, "a task can branch off at a message");
const log = readFileSync(`${root}/data/home/.vouy/sessions/v2/${branch.session}/log.jsonl`, "utf8");
need(log.split("\n").filter((l) => l.includes(`"kind":"turn_started"`)).length === 1 && log.includes("decided.md") && !log.includes("yearly"), "the branch keeps only the first message");
const b = await open({ do: "hub", key, v: 1 });
await b.find((v) => "ok" in v, "hello");
const opened = await b.call("open", { session: branch.session, cwd: path });
need(opened.run && opened.session === branch.session, "the engine opens the branch");
const replay = JSON.stringify(b.all);
need(replay.includes("decided.md") && !replay.includes("yearly"), "the branch shows only the first message");
if (opened.cursor) need(!(await b.call("history", { run: opened.run, cursor: opened.cursor })).error, "older parts of the branch read");
await b.call("prompt", { run: opened.run, key: "b1", prompt: say("go on") });
await b.find((v) => v.turn === "end", "a turn in the branch");
need(b.all.some((v) => v.turn === "end" && v.stopReason === "end_turn"), "the branch takes new messages");
await b.call("stop", { run: opened.run });
b.ws.close();

a.all.length = 0;
await a.call("prompt", { run, key: "kd", prompt: say("RUN:echo wait:END") });
await a.find((v) => v.ask && v.open, "an approval");
need((await a.call("sessions.delete", { sessions: [session] })).error === "Stop this task before you delete it.", "a working task can't be deleted");
await a.call("stop", { run });
await a.find((v) => v.turn === "end", "stopped");
need((await a.call("sessions.delete", { sessions: [copy.session] })).deleted === 1, "a task can be deleted");
await nap(300);
const list = (await a.call("list")).sessions.map((s: any) => s.session);
need(!list.includes(copy.session) && list.includes(session), "the engine's list no longer has it");
need(!existsSync(`${root}/data/home/.vouy/sessions/v2/${copy.session}`), "its folder is gone");
const kept = (name: string) => existsSync(`${root}/data/phone/${name}`) ? JSON.parse(readFileSync(`${root}/data/phone/${name}`, "utf8")) : {};
need(kept("owners.json")[session] !== undefined && ["owners.json", "from.json", "inbox.json"].every((n) => kept(n)[copy.session] === undefined), "the server forgets who owned it");
need((await a.call("sessions.pin", { session: copy.session })).error, "a deleted task can't be pinned");
need((await a.call("sessions.delete", { sessions: [session] })).deleted === 1, "an open task that rests can be deleted");
await nap(2500);
need(!(await a.call("list")).sessions.some((s: any) => s.session === session), "it leaves the list even though it was open");
need(!existsSync(`${root}/data/home/.vouy/sessions/v2/${session}`), "and its folder stays gone");

const first = await a.call("new", { cwd: path });
a.all.length = 0;
await a.call("prompt", { run: first.run, key: "kf", prompt: say("FAIL-NOW make the pricing page") });
const firstEnd = await a.find((v) => v.turn === "end" && v.run === first.run, "the end of a first turn that failed");
need(firstEnd.error, "a first turn that failed says why");
const named = (await a.call("list")).sessions.find((s: any) => s.session === first.session);
need(named?.title === "FAIL-NOW make the pricing page" && named.state === "failed", `a task whose first turn failed keeps its first words as its name ${JSON.stringify(named)}`);
await a.call("stop", { run: first.run });
await a.call("sessions.delete", { sessions: [first.session] });

console.log("all sessions checks passed");
stop();
process.exit(0);
