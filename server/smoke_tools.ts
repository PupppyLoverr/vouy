import { readFileSync, readdirSync, existsSync } from "node:fs";
const link = new URL(process.argv[2]!.replace("vouy://", "https://"));
const [home, work, modelLog, mediaLog] = process.argv.slice(3) as [string, string, string, string];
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
  const find = async (ok: (v: any) => unknown, what: string, from = 0): Promise<any> => {
    for (let i = 0; i < 2400; i++) { const v = all.slice(from).find(ok); if (v) return v; await nap(25); }
    return fail(`never came: ${what}\n${JSON.stringify(all).slice(-2500)}`);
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
const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-tools" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
const a = await open({ do: "hub", key, v: 1 });
await a.find((v) => "ok" in v, "hello");
const cwd = `${work}/aurora`;
const { run } = await a.call("new", { cwd });
need(run, "a task starts");
const tool = (name: string, args: object) => [{ type: "text", text: `TOOL:${name}:${JSON.stringify(args)}:END` }];
let n = 0;
const turn = async (name: string, args: object, choose: string | null) => {
  const from = a.all.length;
  await a.call("prompt", { run, key: `k${++n}`, prompt: tool(name, args) });
  let ask: any = null;
  if (choose) {
    ask = await a.find((v) => v.ask && v.open, `the question for ${name}`, from);
    const option = ask.msg.options.find((o: any) => o.kind === choose)?.optionId;
    await a.call("answer", { run, ask: ask.ask, option });
  }
  await a.find((v) => v.turn === "end", `the end of ${name}`, from);
  return { ask, lines: a.all.slice(from) };
};
const text = (lines: any[]) => lines.filter((v: any) => v.msg?.update?.sessionUpdate === "tool_call_update" && v.msg.update.status === "completed").map((v: any) => JSON.stringify(v.msg.update.content)).join("\n");
const media = `${cwd}/.vouy-media`;
const files = () => existsSync(media) ? readdirSync(media) : [];

const nokey = await turn("media_generate", { modality: "image", prompt: "a red fox" }, "allow_once");
need(nokey.ask.msg.toolCall.name === "media_generate", "making a picture asks first");
need(text(nokey.lines).includes("needs an OpenAI key. Add one on your phone in Settings, AI accounts."), "with no key the answer names the key and where to add it");
need((await a.call("accounts.add_key", { account: "openai", key: "sk-smoke-media-4f2a9c1d" })).account, "a picture key is added from the phone");

const no = await turn("media_generate", { modality: "image", prompt: "a blue fox" }, "reject_once");
need(!files().length && !readFileSync(mediaLog, "utf8").includes("blue fox"), "a refused picture is never asked for or saved");
const yes = await turn("media_generate", { modality: "image", prompt: "a red fox" }, "allow_once");
const pic = files().find((f) => f.endsWith(".png"));
need(pic && text(yes.lines).includes(`.vouy-media/${pic}`), "an allowed picture is made and saved in the task folder");
need(readFileSync(`${media}/${pic}`).subarray(1, 4).toString() === "PNG", "the picture file is real");
need(!JSON.stringify(a.all).includes("sk-smoke-media"), "the key never reaches the phone");

need(!(await a.call("prefs.set", { key: "speech", value: "openai/tts-1" })).error, "the speech model is chosen on the phone");
await turn("media_generate", { modality: "audio", prompt: "SHUSH" }, "reject_once");
need(!files().some((f) => f.endsWith(".mp3")), "refused speech is not made");
const said = await turn("media_generate", { modality: "audio", prompt: "hello from the fox" }, "allow_once");
const mp3 = files().find((f) => f.endsWith(".mp3"));
need(mp3 && text(said.lines).includes(mp3), "allowed speech is saved in the task folder");
const sound = await a.call("files.picture", { path: `${media}/${mp3}` });
need(sound.data && atob(sound.data).startsWith("ID3"), "the phone can fetch the sound to play it");

const docArgs = { output_path: "notes/plan.md", title: "Plan", content: "# Plan\n\nShip it.", format: "markdown" };
await turn("document_create", docArgs, "reject_once");
need(!existsSync(`${cwd}/notes/plan.md`), "a refused document is not written");
const doc = await turn("document_create", docArgs, "allow_once");
need(doc.ask.msg.toolCall.name === "document_create" && existsSync(`${cwd}/notes/plan.md`), "an allowed document is written in the task folder");
await turn("document_create", { ...docArgs, output_path: "../outside.md" }, "allow_once");
need(!existsSync(`${work}/outside.md`), "a document can't be written outside the task folder");

const team = await turn("team_ask", { prompt: "Which cache fits a small server better?", models: ["custom"] }, "allow_once");
need(text(team.lines).includes("consulted"), "asking several models answers when allowed");
const teamNo = await turn("team_ask", { prompt: "Which queue fits a small server better?", models: ["custom"] }, "reject_once");
need(!text(teamNo.lines).includes("consulted"), "a refused ask goes to no model");
await a.call("prefs.set", { key: "several", value: false });
const off = await turn("team_ask", { prompt: "Which cache fits a small server better?", models: ["custom"] }, "allow_once");
need(text(off.lines).includes("Ask several models is off. Turn it on on your phone in Settings, How Vouy works."), "the several setting is read when the tool is used");

const mem = await turn("memory_manage", { action: "list" }, null);
need(text(mem.lines).includes("count"), "an admin's task can read memory without a question");
const tide = await turn("tides", { action: "create", prompt: "Check the build", schedule: "daily 09:00" }, "allow_once");
need(text(tide.lines).includes("\\\"ok\\\":true"), "a Tide can be made from a task");
const listed = await turn("tides", { action: "list" }, null);
need(text(listed.lines).includes("Check the build"), "Tides are listed");
const del = await turn("tides", { action: "delete", name: "Check the build" }, "reject_once");
need(!text(del.lines).includes("\\\"ok\\\":true"), "deleting a Tide asks and a no keeps it");

const { run: second } = await a.call("new", { cwd });
await a.call("prompt", { run: second, key: "k-new", prompt: tool("team_ask", { prompt: "x" }) });
await a.find((v) => v.run === second && v.turn === "end", "a task with several off");
const asked = readFileSync(modelLog, "utf8").trim().split("\n").map((l) => JSON.parse(l)).filter((l) => l.tools.length && JSON.stringify(l.last).includes('{\\"prompt\\":\\"x\\"}'));
need(asked.length && asked.every((l) => !l.tools.includes("team_ask") && l.tools.includes("media_generate")), "team_ask is only offered while several is on");

const at = a.all.length;
await a.call("prompt", { run, key: "k-slow", prompt: tool("media_generate", { modality: "image", prompt: "SLOW fox" }) });
const ask = await a.find((v) => v.ask && v.open && v.msg.toolCall.rawInput?.prompt === "SLOW fox", "the slow question", at);
await a.call("answer", { run, ask: ask.ask, option: "allow_once" });
await nap(1500);
await a.call("stop", { run });
const stopped = await a.find((v) => v.run === run && v.turn === "end", "the end after a stop", at);
await nap(21_000);
need(stopped && files().filter((f) => f.endsWith(".png")).length === 1, "a stopped picture leaves no file");
console.log("All good");
process.exit(0);
