import { readFileSync, writeFileSync } from "node:fs";

type Phone = { all: any[]; find: (ok: (v: any) => unknown, what: string) => Promise<any>; call: (op: string, more?: object) => Promise<any> };
type Need = (ok: unknown, why: string) => void;

const shown = (raw: string) => {
  let text = raw.trim();
  for (;;) {
    const tag = ["vouy-command", "vouy-checkpoint", "system-reminder"].find((t) => text.startsWith(`<${t}>`) || text.startsWith(`<${t} `));
    if (!tag) return text;
    const end = text.indexOf(`</${tag}>`);
    if (end < 0) return "";
    text = text.slice(end + tag.length + 3).trim();
  }
};

export async function commands(a: Phone, need: Need, home: string, path: string) {
  const log = `${home}/../../model.log`;
  writeFileSync(`${home}/.vouy/commands.json`, JSON.stringify({ commands: [{ name: "/ship", text: "Test, then commit", hint: "[note]", prompt: "SHIP-WORDS run the tests, then commit" }] }));
  const list = (await a.call("knows.commands")).items;
  need(list.slice(0, 6).map((c: any) => c.name).join(" ") === "compact review flock usage doctor permissions", "the six commands of the design come first");
  need(list.some((c: any) => c.name === "plan" && c.kind === "shortcut" && c.needs) && list.some((c: any) => c.name === "ship" && c.kind === "yours"), "the desktop's shortcuts and your own commands are listed");
  const { run, session } = await a.call("new", { cwd: path });
  const turn = async (key: string, text: string) => {
    const before = readFileSync(log, "utf8").length;
    const done = a.all.length;
    await a.call("prompt", { run, key, prompt: [{ type: "text", text }] });
    await a.find((v) => a.all.indexOf(v) >= done && v.run === run && v.turn === "end", `the end of ${text}`);
    return readFileSync(log, "utf8").slice(before);
  };
  const plan = await turn("c1", "/plan tidy the readme");
  need(plan.includes("Mode: /plan. First create a clear, concise step-by-step plan") && plan.includes("tidy the readme"), "/plan reaches the model with the desktop's words");
  const ship = await turn("c2", "/ship now");
  need(ship.includes("SHIP-WORDS run the tests, then commit now"), "your own command reaches the model with its words and what came after it");
  const plain = await turn("c3", "/nosuchthing here");
  need(plain.includes("/nosuchthing here") && !plain.includes("vouy-command"), "an unknown command is sent as it is");
  const review = await turn("c4", "/review");
  need(review.includes("Mode: /review. Review the uncommitted changes"), "/review asks the model to look for mistakes");
  for (const [key, name] of [["c5", "/doctor"], ["c6", "/compact"]] as const) {
    const from = a.all.length;
    const sent = await turn(key, name);
    const after = a.all.slice(from).filter((v) => v.run === run);
    need(sent === "" && after.some((v) => v.turn === "end" && !v.error), `${name} is done by the engine, not sent to the model`);
  }
  need(JSON.stringify(a.all).includes("vouy doctor"), "/doctor answers with its checks");
  const said = a.all.filter((v) => v.run === run && JSON.stringify(v).includes("user_message_chunk")).map((v) => JSON.stringify(v));
  need(said.some((s) => s.includes("/plan tidy the readme")) && !said.some((s) => s.includes("Mode: /plan")), "the chat shows what was typed");
  const file = `${home}/.vouy/sessions/v2/${session}/log.jsonl`;
  const lines = readFileSync(file, "utf8").split("\n").filter((l) => l.includes("tidy the readme")).map((l) => JSON.parse(l));
  const mine = lines.filter((l) => l.type === "user").map((l) => shown(String(l.data?.text ?? "")));
  need(lines.some((l) => l.type === "user" && String(l.data?.text).includes("Mode: /plan")) && mine.length > 0 && mine.every((t) => t === "/plan tidy the readme"), `after opening it again, here and on the desktop, it shows what was typed (${JSON.stringify(mine).slice(0, 200)})`);
  return session;
}
