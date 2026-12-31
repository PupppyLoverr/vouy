const link = new URL(process.argv[2]!.replace("vouy://", "https://"));
const [home, server] = [process.argv[3]!, process.argv[4]!];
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
const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-accounts" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
const p = await open({ do: "hub", key, v: 1 });
await p.find((v) => "ok" in v, "hello");
const file = (name: string) => require("fs").readFileSync(`${home}/.vouy/${name}`, "utf8");

const first = await p.call("accounts.list");
const custom = first.accounts.find((a: any) => a.id === "custom");
need(custom?.default && custom.how === "admin" && custom.works, "the server's own model shows as set on the server");
need(first.add.some((a: any) => a.id === "anthropic" && a.flow === "key") && first.machine === "Smoke box", "it offers accounts to add");

const added = await p.call("accounts.add_key", { account: "gemini", key: "AIza-smoke-secret-9c1d" });
need(added.account.hint === "AIza-…9c1d" && added.account.works, "a key adds an account and shows only its end");
need(!file("keys.json").includes("smoke-secret") && !file("settings.json").includes("smoke-secret"), "the key is sealed on disk");
const helper = Bun.spawnSync([server, "provider-key", "gemini"], { env: { HOME: home } });
need(JSON.parse(String(helper.stdout)).token === "AIza-smoke-secret-9c1d", "the engine's key helper opens it");
need(!JSON.stringify(await p.call("accounts.list")).includes("smoke-secret"), "no answer holds the key");

const probe = await p.call("accounts.own_probe", { url: "http://127.0.0.1:8404/v1/chat/completions", kind: "openai", key: "sk-office-777" });
need(probe.models?.includes("fake-1"), "your own provider lists its models");
const own = await p.call("accounts.own_save", { name: "Office models", url: "http://127.0.0.1:8404/v1", kind: "openai", key: "sk-office-777", models: [{ id: "fake-1", on: true }] });
need(own.account?.id === "office-models" && own.account.name === "Office models", "your own provider is saved with its name");
need((await p.call("accounts.own_get", { account: "office-models" })).url === "http://127.0.0.1:8404/v1", "it reads back without the key");
const picked = await p.call("accounts.default", { account: "office-models", model: "fake-1", effort: "high" });
need(picked.models.some((m: any) => m.account === "office-models" && m.default) && picked.effort === "high", "it becomes the default");
need(picked.effort_labels.xhigh === "Extra", "the picker gets effort names");

const folders = await p.call("folders");
const { run } = await p.call("new", { cwd: `${folders.work}/aurora` });
await p.call("prompt", { run, key: "a1", prompt: [{ type: "text", text: "say hello" }] });
await p.find((v) => v.turn === "end", "the end of a turn on the new default");
await nap(300);
need(require("fs").readFileSync(process.argv[5]!, "utf8").includes("Bearer sk-office-777"), "a task uses the new account and its sealed key");

const flow = await p.call("accounts.signin", { account: "codex" });
if (flow.error) console.log("   sign-in could not start here:", flow.error);
else {
  need(flow.url.startsWith("https://") && flow.wait === "paste", "a browser sign-in gives the page to open");
  need((await p.call("accounts.signin_finish", { flow: flow.flow, address: "http://localhost:1455/auth/callback?code=x&state=wrong" })).error, "an address from another sign-in is refused");
}
need((await p.call("accounts.signin", { account: "anthropic" })).error, "a key account has no browser sign-in");

need(!(await p.call("accounts.remove", { account: "gemini" })).error, "an account can be removed");
need(!file("keys.json").includes("gemini"), "its key is gone");
need((await p.call("accounts.fallback", { mode: "stop" })).fallback_label === "Stop and tell me", "what happens on failure can be chosen");
need((await p.call("accounts.remove", { account: "custom" })).error, "a key the server set can't be removed from a phone");
need((await p.call("accounts.save_signin", { account: "openrouter", key: "sk-or-planted" })).error && !file("keys.json").includes("planted"), "inner helper ops can't be called from a phone");
need((await p.call("accounts.own_probe", { account: "office-models", url: "http://127.0.0.1:9/v1", kind: "openai", key: "" })).error === "This is a new address, so type the key again.", "a saved key is not sent to a new address");
console.log("All good");
process.exit(0);
