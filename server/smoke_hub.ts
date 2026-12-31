const link = new URL(process.argv[2]!.replace("vouy://", "https://"));
const remove = process.argv.slice(3);
const fail = (why: string): never => { console.error("FAILED:", why); process.exit(1); };
const need = (ok: unknown, why: string) => { if (!ok) fail(why); console.log("ok", why); };
const nap = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
setTimeout(() => fail("took over two minutes"), 120_000);

const open = async (hello: object) => {
  const ws = new WebSocket(`wss://${link.host}/`, { tls: { rejectUnauthorized: false } } as any);
  const all: any[] = [];
  let closed = false;
  ws.onmessage = (m) => { all.push(JSON.parse(String(m.data))); };
  ws.onclose = () => { closed = true; };
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("no connection")); });
  ws.send(JSON.stringify(hello));
  const find = async (ok: (v: any) => unknown, what: string, from = 0): Promise<any> => {
    for (let i = 0; i < 1200; i++) { const v = all.slice(from).find(ok); if (v) return v; await nap(25); }
    return fail(`never came: ${what}\n${JSON.stringify(all).slice(-1500)}`);
  };
  let id = 0;
  const call = async (op: string, more: object = {}) => {
    const mine = ++id;
    ws.send(JSON.stringify({ id: mine, op, ...more }));
    const v = await find((v) => v.id === mine, op);
    return v.error ? { error: v.error } : v.ok;
  };
  return { ws, all, find, call, gone: () => closed };
};
const phone = async (key: string) => {
  const p = await open({ do: "hub", key, v: 1 });
  need((await p.find((v) => "ok" in v, "hello")).ok, "a phone joins");
  return p;
};
const seqs = (all: any[], run: string) => all.filter((v) => v.run === run && v.seq).map((v) => v.seq);
const say = (text: string) => [{ type: "text", text }];

const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-hub" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
need(key, "a link connects a phone");
let a = await phone(key);
need(a.all[0].name && a.all[0].v === 1, "the server says its name");
const { path } = await a.call("new_folder", { name: `hub-${Date.now()}` });
need((await a.call("folders")).folders.some((f: string) => path.endsWith(`/${f}`)), "a project can be made");

const { run, session, options } = await a.call("new", { cwd: path });
need(run && session && options.length, "a task starts, with its options");
const line = (n: string) => `RUN:echo OUT-${n}-$((40+2)) >> ${n}.txt && cat ${n}.txt:END`;
need(!(await a.call("prompt", { run, key: "k1", prompt: say(line("one")) })).steer, "a message is taken at once");
const ask = await a.find((v) => v.ask && v.open, "an approval");
need(ask.msg.options.length > 1, "an approval arrives with its choices");
need((await a.call("answer", { run, ask: ask.ask, option: "made-up" })).error, "a choice that wasn't given is refused");
need((await a.call("list")).sessions.find((s: any) => s.session === session)?.state === "waiting", "the list says it waits");

const last = Math.max(...seqs(a.all, run));
a.ws.close();
await nap(1500);
a = await phone(key);
const back = await a.call("open", { session, cwd: path, run, after: last });
need(back.run === run && !back.reset && back.state === "waiting", "the same task is still there after the line dropped");
const still = await a.find((v) => v.ask && v.open, "the approval again");
const b = await phone(key);
need((await b.call("open", { session, cwd: path })).reset, "a second phone gets the whole task");
const optionId = still.msg.options.find((o: any) => o.kind === "allow_once").optionId;
need((await a.call("answer", { run, ask: still.ask, option: optionId })).gone === false, "it can be answered after coming back");
need((await b.call("answer", { run, ask: still.ask, option: optionId })).gone === true, "a second answer is told it is late");
const end = await a.find((v) => v.turn === "end", "the end of the turn");
need(end.stopReason === "end_turn", "the turn ends well");
await b.find((v) => v.turn === "end", "the end for the second phone");
need(JSON.stringify(b.all).includes("OUT-one-42"), "the command ran");
const all = seqs(b.all, run);
need(all.every((n, i) => i === 0 || n === all[i - 1] + 1), "each update comes once and in order");
need(seqs(a.all, run)[0] === last + 1, "a phone that returns gets only what it missed");
const users = b.all.filter((v) => v.msg?.update?.sessionUpdate === "user_message_chunk");
console.log("   user echoes:", users.length, JSON.stringify(users.map((u) => u.msg.update._meta ?? null)));

a.all.length = 0;
const twice = await Promise.all([1, 2].map(() => a.call("prompt", { run, key: "k2", prompt: say(line("two")) })));
need(twice.every((t) => t.steer === false), "a message sent twice gets one answer");
const second = await a.find((v) => v.ask && v.open, "its approval");
await a.call("answer", { run, ask: second.ask, option: optionId });
await a.find((v) => v.turn === "end", "its end");
await nap(300);
need(a.all.filter((v) => v.turn === "end").length === 1 && !JSON.stringify(a.all).includes("OUT-two-42\\nOUT-two-42"), "a message sent twice runs once");

a.all.length = 0;
await a.call("prompt", { run, key: "k3", prompt: say("SLOW please") });
a.ws.close();
await nap(7000);
a = await phone(key);
await a.call("open", { session, cwd: path, run, after: Math.max(...seqs(b.all, run)) - 1 });
const other = b.all.filter((v) => v.turn === "end").length;
need(other === 3, "work goes on with the phone away");
const kept = b.all.filter((v) => v.msg?.update?.sessionUpdate === "agent_message_chunk").length;
need(kept > 1, "the answer is kept");

a.all.length = 0;
await a.call("prompt", { run, key: "k4", prompt: say(line("four")) });
await a.find((v) => v.ask && v.open, "an approval to stop at");
await a.call("stop", { run });
await a.find((v) => v.turn === "end", "the end after a stop");
need((await a.call("list")).sessions.find((s: any) => s.session === session)?.state !== "waiting", "a stop ends the wait");

const other_mode = back.options.find((o: any) => o.id === "mode")?.options.find((o: any) => o.value === "full-access");
need(other_mode, "a task offers its modes");
need(!(await a.call("option", { run, config: "mode", value: other_mode.value })).error, "an option can be changed");
await b.find((v) => v.options?.find((o: any) => o.id === "mode")?.currentValue === other_mode.value, "the new mode on the other phone");
need((await a.call("option", { run, config: "provider", value: "no-such-provider" })).error, "a wrong option is refused with a reason");
need(!(await a.call("rename", { run, title: "Smoke task" })).error, "a task can be renamed");
need((await a.call("list")).sessions.find((s: any) => s.session === session)?.title === "Smoke task", "the list shows the new name");

const burst = await Promise.all(Array.from({ length: 300 }, () => a.call("files.projects")));
const held = burst.filter((r: any) => String(r.error).startsWith("Too many requests at once"));
need(held.length > 0 && held.length < 300, `a flood of requests is held back (${held.length} of 300)`);
need(!(await a.call("files.projects")).error, "requests work again after a flood");

if (remove.length) {
  need(Bun.spawnSync(remove).exitCode === 0, "the device is removed");
  for (let i = 0; i < 220 && !a.gone(); i++) await nap(100);
  need(a.gone(), "a removed phone is cut off");
}
console.log("All good");
process.exit(0);
