import { appendFileSync, mkdirSync, writeFileSync } from "node:fs";
const link = new URL(process.argv[2]!.replace("vouy://", "https://"));
const home = process.argv[3]!;
const fail = (why: string): never => { console.error("FAILED:", why); process.exit(1); };
const need = (ok: unknown, why: string) => { if (!ok) fail(why); console.log("ok", why); };
const nap = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
const open = async (hello: object) => {
  const ws = new WebSocket(`wss://${link.host}/`, { tls: { rejectUnauthorized: false } } as any);
  const all: any[] = [];
  ws.onmessage = (m) => { all.push(JSON.parse(String(m.data))); };
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("no connection")); });
  ws.send(JSON.stringify(hello));
  const find = async (ok: (v: any) => unknown, what: string) => {
    for (let i = 0; i < 1200; i++) { const v = all.find(ok); if (v) return v; await nap(25); }
    return fail(`never came: ${what}`);
  };
  let id = 0;
  const call = async (op: string, more: object = {}) => {
    const mine = ++id;
    ws.send(JSON.stringify({ id: mine, op, ...more }));
    const v = await find((v) => v.id === mine, op);
    return v.error ? { error: v.error } : v.ok;
  };
  return { find, call };
};
const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-usage" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
const a = await open({ do: "hub", key, v: 1 });
await a.find((v) => "ok" in v, "hello");
const base = await a.call("usage.get", { range: "all" });
const now = Date.now(), day = 86_400_000;
const call = (at: number, provider: string, model: string, input: number, output: number) =>
  JSON.stringify({ kind: "item", type: "model_call", data: { at_ms: at, purpose: "turn", outcome: "completed", provider, model, input_tokens: input, output_tokens: output, cache_read_tokens: 0, cost_usd: null } });
mkdirSync(`${home}/.vouy/sessions/v2/smoke-usage`, { recursive: true });
writeFileSync(`${home}/.vouy/sessions/v2/smoke-usage/log.jsonl`, [
  call(now - 1000, "anthropic", "claude-opus-5-5", 1_000_000, 100_000),
  call(now - 3 * day, "ollama", "qwen3-coder", 400_000, 20_000),
  call(now - 20 * day, "openai", "gpt-6", 200_000, 10_000),
].join("\n") + "\n");
appendFileSync(`${home}/.vouy/sessions/v2/index.jsonl`, JSON.stringify({ id: "smoke-usage", workspace: "/srv/elsewhere/aurora", title: "Save button", updated: now }) + "\n");
const week = await a.call("usage.get", { range: "7d", tz: 0 });
need(week.days.length === 7, "seven days");
need(week.tokens - (base.range ? 0 : 0) >= 1_520_000, "the week counts its tokens");
const opus = week.models.find((m: any) => m.model === "claude-opus-5-5");
need(opus?.title === "Opus 5.5" && Math.abs(opus.cost - 22.5) < 0.01, "cost per model is counted like the desktop");
need(week.models.find((m: any) => m.model === "qwen3-coder")?.free === true, "a local model is free");
need(!week.models.some((m: any) => m.model === "gpt-6"), "older calls stay out of the week");
const aurora = week.projects.find((p: any) => p.project === "aurora");
need(aurora && aurora.tokens === 1_520_000 && Math.abs(aurora.cost - 22.5) < 0.01, "tokens and cost by project");
const limits = await a.call("usage.limits");
need(Array.isArray(limits.items) && limits.items.every((l: any) => l.title && l.used >= 0 && l.used <= 1), `limits answer honestly (${limits.items?.length} rows)`);
const month = await a.call("usage.get", { range: "30d", tz: -300 });
need(month.days.length === 30 && month.models.some((m: any) => m.title === "GPT-6"), "thirty days");
const all = await a.call("usage.get", { range: "all" });
need(all.calls >= base.calls + 3 && all.tasks >= 1, "all time");
console.log("All good");
process.exit(0);
