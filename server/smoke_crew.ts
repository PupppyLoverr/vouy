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
const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-crew" });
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
const { path } = await call("new_folder", { name: "site" });
const wait = async (ok: () => Promise<unknown>, what: string, tries = 200) => {
  for (let i = 0; i < tries; i++) { if (await ok()) return; await nap(300); }
  fail(`never happened: ${what}`);
};

let t0 = performance.now();
let list = await call("crew.list");
need(list.mates?.length === 6 && performance.now() - t0 < 1000, `the six ready teammates are listed (${Math.round(performance.now() - t0)} ms)`);
const scout = list.mates.find((m: any) => m.id === "crew:scout");
need(scout.job && scout.look === "scout" && scout.colour === "#E0812C" && scout.hats.head === "goggles" && scout.access === "read", "a teammate has job, look, colour, hats and access");
const looks = await call("crew.looks");
need(looks.colours.length === 12 && looks.head.length === 12, "the look parts are offered");

const pixel = await call("crew.new", { name: "Pixel", job: "Draws icons", rules: "Keep shapes simple", fur: "fur-teal", hats: { head: "beanie", face: null, neck: null, feet: null }, access: "read", first: true });
need(pixel.id === "pixel" && pixel.look === "fur-teal+beanie" && pixel.colour === "#1D9F8C", "a new teammate is made with its look");
const crewFile = JSON.parse(await Bun.file(`${home}/.vouy/crew.json`).text());
need(Array.isArray(crewFile) && crewFile[0].role === "Draws icons", "it is saved in the desktop's crew.json");
const ed = await call("crew.edit", { mate: "crew:scout", rules: "Answer in one line", model: "fake-1", look: "fur-gold+crown" });
need(ed.rules === "Answer in one line" && ed.model === "fake-1" && ed.fur === "fur-gold" && ed.job === scout.job, "a ready teammate is edited and keeps its job");

const sent = await call("crew.send", { to: "crew:scout", text: "did anyone ask for the yearly toggle?" });
need(sent.message?.from === "you" && sent.answering[0] === "crew:scout", "a one-to-one message is taken at once");
await wait(async () => (await call("crew.chat", { with: "crew:scout" })).messages.length >= 2, "Scout answers");
let chat = await call("crew.chat", { with: "crew:scout" });
need(chat.messages[1].from === "crew:scout" && chat.messages[1].text === "done: hello" && chat.answering.length === 0, "Scout really answered through the engine");
const log = await Bun.file(process.argv[4]!).text();
need(log.includes("Answer in one line") && log.includes("yearly toggle"), "the answer used Scout's rules and the message");

const all2 = await call("crew.send", { to: "everyone", text: "@Tester @Critic can you look at pricing?" });
need(all2.answering.join() === "crew:tester,crew:critic", "@mentions pick who answers in the Everyone chat");
await wait(async () => (await call("crew.chat", { with: "everyone" })).messages.filter((m: any) => m.from !== "you").length >= 2, "both answer");
chat = await call("crew.chat", { with: "everyone" });
need(chat.messages[0].mentions.join() === "crew:tester,crew:critic" && chat.count === 7, "the Everyone chat shows mentions and how many are in it");
need((await call("crew.chat", { with: "crew:scout" })).messages.length === 2, "the one-to-one chat stays apart");

const slow = await call("crew.send", { to: "crew:maker", text: "SLOW think about it" });
await wait(async () => (await call("crew.chat", { with: "crew:maker" })).answering.length === 1, "Maker is writing");
need((await call("crew.list")).mates.find((m: any) => m.id === "crew:maker").state === "working", "the list shows who is working");
need((await call("crew.stop", { with: "crew:maker" })).error === undefined, "stop is taken");
await nap(6500);
chat = await call("crew.chat", { with: "crew:maker" });
need(chat.answering.length === 0 && chat.messages.length === 1 && slow.message.id === chat.messages[0].id, "a stopped answer writes nothing");

const conv = `${home}/.vouy/crew/conversation.jsonl`;
const card = { id: `msg-${Date.now()}-9`, from_bot: "crew:maker", forwarded_to: null, text: "I can do that.", ts_ms: Date.now(), dm: "crew:maker", task: "Bring the yearly toggle back", people: ["crew:maker", "crew:critic"] };
const choice = { id: `msg-${Date.now()}-10`, from_bot: "crew:writer", forwarded_to: null, text: "Which title?", ts_ms: Date.now() + 1, choices: ["Logging in keeps your page", "Aurora 0.4.2 keeps your place"] };
await Bun.write(conv, (await Bun.file(conv).text()) + JSON.stringify(card) + "\n" + JSON.stringify(choice) + "\n");
chat = await call("crew.chat", { with: "crew:maker" });
const offered = chat.messages.at(-1);
need(offered.card?.kind === "task" && offered.card.people.length === 2 && offered.card.started === null, "a task card shows in the chat");
const picked = await call("crew.pick", { message: choice.id, choice: "Aurora 0.4.2 keeps your place" });
need(picked.answering[0] === "crew:writer", "a choice is sent as the answer");

const task = await call("crew.task_new", { from: offered.id, project: "site" });
need(task.id?.startsWith("relay-") && task.state === "running" && task.people[0].state === "working", "a crew task starts from the card");
await wait(async () => (await call("crew.task", { task: task.id })).state === "done", "the crew task finishes");
let t = await call("crew.task", { task: task.id });
need(t.people[0].state === "done" && t.people[1].state === "unsure" && t.project === "site", "each leg's state is shown");
need((await call("crew.chat", { with: "crew:maker" })).messages.find((m: any) => m.id === offered.id).card.started === task.id, "the card knows its task started");
const relayFile = JSON.parse(await Bun.file(`${home}/.vouy/crew/relays/${task.id}.json`).text());
need(relayFile.version === 1 && relayFile.legs.length === 2 && relayFile.state === "done", "it is saved as the desktop saves a relay");
need((await call("crew.chat", { with: "everyone" })).messages.some((m: any) => m.text.startsWith("We finished")), "the crew says it finished in the Everyone chat");

const long = await call("crew.task_new", { goal: "SLOW make the pricing page one page", people: ["crew:maker", "crew:writer"], project: "site", title: "One pricing page" });
need(long.title === "One pricing page", "a crew task with a goal, people and project");
need((await call("crew.task_tell", { task: long.id, text: "Start on monthly." })).error === undefined, "the crew is told something");
const paused = await call("crew.task_pause", { task: long.id });
need(paused.pausing === true, "pause waits for the running leg");
await wait(async () => (await call("crew.task", { task: long.id })).state === "paused", "it pauses after the leg");
t = await call("crew.task", { task: long.id });
need(t.people[0].state === "done" && t.people[1].state === "next", "the next leg waits");
need((await call("crew.task_start", { task: long.id })).state === "running", "it goes on");
await wait(async () => (await call("crew.task", { task: long.id })).state === "done", "it finishes");
const prompts = (await Bun.file(process.argv[4]!).text());
need(prompts.includes("Start on monthly."), "the next leg read what the crew was told");

const stop = await call("crew.task_new", { goal: "SLOW again", people: ["crew:maker"], project: "site" });
await nap(1500);
t = await call("crew.task_stop", { task: stop.id });
need(t.state === "stopped" && t.reason === "You stopped it.", "stop ends a crew task now");
need((await call("crew.tasks")).tasks.length === 3, "the crew tasks are listed");

need((await call("crew.remove", { mate: "crew:keeper" })).error === undefined && !(await call("crew.list")).mates.some((m: any) => m.id === "crew:keeper"), "a ready teammate is put away");
const away = await call("crew.away");
need(away.mates?.length === 1 && away.mates[0].id === "crew:keeper" && away.mates[0].name && away.mates[0].look, "the put away teammate is listed to bring back");
need((await call("crew.bring", { mate: "crew:keeper" })).id === "crew:keeper", "and comes back");
need((await call("crew.away")).mates.length === 0, "nobody is put away after that");
need((await call("crew.remove", { mate: "pixel" })).error === undefined, "a made teammate is removed");
const folders = await call("folders");
const up = await call("files.upload", { cwd: `${folders.work}/aurora`, name: "Price idea.png", size: 4, at: 0, data: "iVBORw==" });
need(up.done && up.path.includes("/aurora/.vouy/uploads/"), "a picture from the phone is uploaded");
const withFile = await call("crew.send", { to: "crew:maker", text: "use this", files: [up.path] });
need(withFile.message?.text === `use this @${up.path}`, "a teammate gets the uploaded file");
need((await call("crew.send", { to: "crew:maker", text: "x", files: ["/etc/passwd"] })).error, "a file outside the projects can't be sent");
await call("crew.stop", { with: "crew:maker" });
need((await call("crew.send", { to: "everyone", text: "x".repeat(6001) })).error === "This message is 1 characters too long.", "a long message is refused");
for (const op of ["crew.post", "crew.task_done", "tides.finish", "tides.touch", "texts.paired", "git.told"]) {
  need((await call(op, { to: "everyone", text: "x" })).error?.startsWith("This server is older or newer"), `a phone can't send ${op}`);
}
console.log("all crew checks passed");
process.exit(0);
