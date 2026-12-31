import { readFileSync, writeFileSync } from "node:fs";

type Phone = { all: any[]; find: (ok: (v: any) => unknown, what: string) => Promise<any>; call: (op: string, more?: object) => Promise<any> };
type Need = (ok: unknown, why: string) => void;

export async function memberCommands(owner: Phone, member: Phone, need: Need, home: string, log: string, cwd: string) {
  writeFileSync(`${home}/.vouy/commands.json`, JSON.stringify({ commands: [{ name: "/ship", text: "Test, then commit", prompt: "OWNER-SHIP-WORDS commit it" }] }));
  const ship = (got: any) => (got.items ?? []).some((c: any) => c.name === "ship");
  need(ship(await owner.call("knows.commands")), "the owner sees their own commands");
  need(!ship(await member.call("knows.commands", { own: true })), "a member never sees the owner's own commands, even when asking for them");
  need((await member.call("knows.expand", { said: "/ship", own: true })).error, "a member can't ask the server to expand a command");
  const { run } = await member.call("new", { cwd });
  need(run, "a member starts a task");
  const before = readFileSync(log, "utf8").length;
  const done = member.all.length;
  await member.call("prompt", { run, key: "m1", prompt: [{ type: "text", text: "/ship MEMBER-NOW" }] });
  await member.find((v) => member.all.indexOf(v) >= done && v.run === run && v.turn === "end", "the end of the member's turn");
  const got = readFileSync(log, "utf8").slice(before);
  need(got.includes("/ship MEMBER-NOW") && !got.includes("OWNER-SHIP-WORDS"), "a member's /ship goes to the model as typed, without the owner's words");
  const plan = readFileSync(log, "utf8").length;
  const next = member.all.length;
  await member.call("prompt", { run, key: "m2", prompt: [{ type: "text", text: "/plan MEMBER-PLAN" }] });
  await member.find((v) => member.all.indexOf(v) >= next && v.run === run && v.turn === "end", "the end of the member's /plan");
  need(readFileSync(log, "utf8").slice(plan).includes("Mode: /plan. First create a clear"), "a member's /plan gets the desktop's words");
}
