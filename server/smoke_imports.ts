const link = new URL(process.argv[2]!.replace("vouy://", "https://"));
const [home, work] = [process.argv[3]!, process.argv[4]!];
const fail = (why: string): never => { console.error("FAILED:", why); process.exit(1); };
const need = (ok: unknown, why: string) => { if (!ok) fail(why); console.log("ok", why); };
const nap = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
setTimeout(() => fail("took over two minutes"), 120_000);
const open = async (hello: object) => {
  const ws = new WebSocket(`wss://${link.host}/`, { tls: { rejectUnauthorized: false } } as any);
  const all: any[] = [];
  ws.onmessage = (m) => { all.push(JSON.parse(String(m.data))); };
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("no connection")); });
  ws.send(JSON.stringify(hello));
  const find = async (ok: (v: any) => unknown, what: string): Promise<any> => {
    for (let i = 0; i < 2400; i++) { const v = all.find(ok); if (v) return v; await nap(25); }
    return fail(`never came: ${what}\n${JSON.stringify(all).slice(-1500)}`);
  };
  let id = 0;
  const call = async (op: string, more: object = {}) => {
    const mine = ++id;
    ws.send(JSON.stringify({ id: mine, op, ...more }));
    const v = await find((v) => v.id === mine, op);
    return v.error ? { error: v.error } : v.ok;
  };
  return { ws, all, find, call };
};
const fs = require("fs");
const put = (path: string, text: string) => { fs.mkdirSync(require("path").dirname(path), { recursive: true }); fs.writeFileSync(path, text); };
const lines = (...v: object[]) => v.map((x) => JSON.stringify(x)).join("\n");
for (let i = 0; i < 3; i++) put(`${home}/.claude/projects/-a-aurora/c${i}.jsonl`, lines(
  { type: "user", cwd: `${work}/aurora`, message: { role: "user", content: `Fix bug number ${i} in the login page` } },
  { type: "assistant", message: { role: "assistant", content: [{ type: "text", text: `Fixed bug ${i}.` }] } }));
put(`${home}/.codex/sessions/2026/12/r1.jsonl`, lines(
  { type: "session_meta", payload: { cwd: "/elsewhere/site" } },
  { type: "response_item", payload: { role: "user", content: [{ type: "input_text", text: "Make the footer smaller" }] } },
  { type: "response_item", payload: { role: "assistant", content: [{ type: "output_text", text: "Done." }] } }));
put(`${home}/.config/Cursor/User/workspaceStorage/x1/workspace.json`, JSON.stringify({ folder: `file://${work}/site` }));

const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-imports" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
const p = await open({ do: "hub", key, v: 1 });
await p.find((v) => "ok" in v, "hello");

const t0 = performance.now();
const scan = await p.call("imports.scan");
console.log(`   scan took ${Math.round(performance.now() - t0)} ms`);
const tool = (id: string) => scan.tools.find((t: any) => t.id === id);
need(tool("claude")?.chats === 3 && tool("claude").new === 3 && tool("claude").projects === 1, "Claude Code chats are counted");
need(tool("codex")?.chats === 1 && tool("cursor")?.projects === 1 && tool("cursor").chats === 0, "Codex chats and Cursor projects are counted");
need(scan.none.includes("Aider") && scan.none.includes("Gemini CLI") && !scan.running, "tools with nothing say so");
need((await p.call("imports.pick", { tool: "codex", on: false })).on === false, "a pick is kept on the server");
const picked = (await p.call("imports.scan")).tools.find((t: any) => t.id === "codex");
need(picked.on === false && picked.picked === true, "the scan remembers the pick, also for a phone that comes back");
need((await p.call("imports.pick", { tool: "zed", on: true })).error, "an unknown tool can't be picked");
await p.call("imports.pick", { tool: "codex", on: true });

const [brought, prog] = await Promise.all([p.call("imports.bring", { tools: ["claude", "codex", "cursor"] }), p.call("imports.progress")]);
need(brought.brought === 4 && brought.skipped === 0, "the chosen chats are brought");
need(typeof prog.running === "boolean" && "done" in prog, "progress answers while bringing");
need((await p.call("imports.bring", { tools: ["claude"] })).skipped === 3, "bringing again makes no copies");
need((await p.call("imports.scan")).tools.find((t: any) => t.id === "claude").new === 0, "nothing is new after that");

const list = await p.call("list");
const mine = list.sessions.filter((s: any) => String(s.session).startsWith("imp-"));
need(mine.length >= 4, "the engine lists the brought chats");
const one = mine.find((s: any) => String(s.title).includes("bug number 1"));
need(one && String(one.cwd).endsWith("/aurora"), "a chat keeps its title and project");
const codex = mine.find((s: any) => String(s.session).startsWith("imp-codex"));
need(codex && String(codex.cwd).endsWith("/site"), "a chat from a missing folder lands in the project with its name");
const opened = await p.call("open", { session: one.session, cwd: one.cwd });
if (!opened.run) console.log("   open said:", JSON.stringify(opened));
need(opened.run && !opened.error, "a brought chat opens");
need((await p.call("imports.bring", { tools: [] })).error, "bringing nothing is refused");
console.log("All good");
process.exit(0);
