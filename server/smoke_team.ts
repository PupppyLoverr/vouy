const link = new URL(process.argv[2]!.replace("vouy://", "https://"));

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
const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-team" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
const owner = await open({ do: "hub", key, v: 1 });
await owner.find((v) => "ok" in v, "hello");
const before = await owner.call("team.get");
need(before.org === false && before.admin === true, "without an organization the owner sees just this server");
need((await owner.call("team.invite", { email: "a@b.io" })).error, "nobody can be invited without an organization");

const res = await fetch(`https://${link.host}/api/setup`, { method: "POST", headers: { "content-type": "application/json" }, tls: { rejectUnauthorized: false },
  body: JSON.stringify({ hosting_mode: "reverse-proxy", org_name: "Smoke Org", admin_email: "boss@smoke.io", admin_name: "Boss" }) } as any);
const { token } = await res.json() as any;
need(token, "an organization is set up");
const boss = await open({ do: "hub", token, v: 1 });
await boss.find((v) => "ok" in v, "hello");

const team = await boss.call("team.get");
need(team.org && team.name === "Smoke Org" && team.admin && team.seats === 10 && team.left === 9, "the team shows its name and seats");
need(team.members.length === 1 && team.members[0].you && team.members[0].label === "You, admin", "you are on it as admin");
const inv = await boss.call("team.invite", { email: "ines@smoke.io", name: "Ines" });
need(inv.member.state === "invited" && inv.member.role === "member" && inv.left === 8, "someone can be invited");
need((await boss.call("team.invite", { email: "ines@smoke.io" })).error, "the same person can't be invited twice");
await boss.find((v) => v.news === "team", "news after a change");
need((await boss.call("team.member", { member: inv.member.id, role: "admin" })).member.role === "admin", "a role can be changed");
need((await boss.call("team.member", { member: inv.member.id, on: false })).member.state === "off", "someone can be turned off");
need((await boss.call("team.member", { member: team.members[0].id, role: "member" })).error, "the last admin can't step down");
need((await boss.call("team.remove", { member: inv.member.id })).left === 9, "someone can be removed");
const f = await boss.call("team.features", { flock: false });
need(f.features.find((x: any) => x.id === "flock").on === false && f.features.find((x: any) => x.id === "tides").on, "what members may use can be set");
need((await boss.call("team.get")).features.find((x: any) => x.id === "flock").on === false, "and it stays");

const png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
const me = await boss.call("team.me_set", { name: "Sam Boss", does: "Developer", use_name: true, picture: png });
need(me.name === "Sam Boss" && me.does === "Developer" && me.picture?.startsWith("data:image/png") && me.role_label === "Admin", "your own name, picture and work are saved");
need((await boss.call("team.get")).members[0].name === "Sam Boss", "your name changes on the team too");
need((await boss.call("team.me_set", { picture: "data:image/gif;base64,R0lGODlh" })).error, "a picture must be a JPEG or PNG");

const folders = await boss.call("folders");
const { run } = await boss.call("new", { cwd: `${folders.work}/aurora` });
need(run, "a task starts with your name passed to the engine");
await boss.call("prompt", { run, key: "t1", prompt: [{ type: "text", text: "hi" }] });
await boss.find((v) => v.turn === "end", "the end of the turn");
need((await owner.call("team.me")).name, "the owner's phone still has its own profile");

await Bun.write(`${folders.work}/../data/home/.vouy/telegram.json`, JSON.stringify({ token: "1:smoke", enabled: true, code: "246810", code_at: Math.floor(Date.now() / 1000) }));
need((await boss.call("texts.get")).bridges[0].code === "246810", "an admin sees the Telegram pairing code");
const ann = await boss.call("team.invite", { email: "ann@smoke.io", name: "Ann", role: "admin" });
need((await boss.call("team.member", { member: team.members[0].id, role: "member" })).member.role === "member", "an admin can step down when another admin is there");
const member = await open({ do: "hub", token, v: 1 });
await member.find((v) => "ok" in v || v.error, "hello as a member");
const mt = await member.call("team.get");
need(mt.admin === false, "the team knows you are a member now");
need((await member.call("team.features", { flock: true })).error === "Only an admin can change the team.", "a member can't change what members may use");
need((await member.call("accounts.add_key", { account: "gemini", key: "AIza-member-key-1234" })).error === "Only an admin can change AI accounts.", "a member can't change AI accounts");
need((await member.call("accounts.save_signin", { account: "openrouter", key: "sk-or-member" })).error, "a member can't reach inner account ops");
need((await member.call("texts.may", { commands: "always" })).error === "Only an admin can change this.", "a member can't change what texts may do");
need(!JSON.stringify(await member.call("texts.get")).includes("246810"), "a member never sees the Telegram pairing code");
need((await member.call("imports.bring", { tools: ["claude"] })).error === "Only an admin can bring chats in.", "a member can't bring chats");
for (const [op, more] of [["screen.watch", { seconds: 30 }], ["screen.shot", {}], ["screen.let", { click: true }]] as const) need((await member.call(op, more)).error === "Only the owner can look at this computer's screen.", `a member can't use ${op}`);
need((await member.call("flock.get")).error === "Your admin turned off Flock for members.", "a feature that is off is closed to members");
need((await boss.call("team.member", { member: ann.member.id, on: true })).error, "the old socket is a member too");
need((await boss.call("usage.get")).error === "Only an admin can see what this server used.", "the old socket can't see usage after stepping down");
need((await boss.call("prefs.set", { key: "effort", value: "high" })).error === "Only an admin can change this.", "or change the server's settings");
need((await boss.call("machine.remove", { device: "x" })).error, "or remove apps");
const theirs = await owner.call("new", { cwd: `${folders.work}/aurora` });
await owner.call("prompt", { run: theirs.run, key: "o1", prompt: [{ type: "text", text: "the owner's own words" }] });
await owner.find((v) => v.turn === "end" && v.run === theirs.run, "the end of the owner's turn");
need((await owner.call("git.undo", { session: theirs.session })).turns, "the owner sees the Undo list of their task");
for (const op of ["git.undo", "git.undo_back", "git.undo_redo"]) {
  need((await member.call(op, { session: theirs.session, ord: -1 })).error === "That task is not there anymore.", `a member can't reach ${op} on someone else's task`);
}
const device = "phone-of-ann";
const k = Buffer.alloc(32, 7).toString("base64");
need(!(await owner.call("push.register", { device, token: "ab".repeat(32), key: k })).error, "the owner registers a phone");
need((await member.call("push.get", { device })).error === "This phone belongs to someone else on this server.", "a member can't read the owner's phone");
need((await member.call("push.forget", { device })).error, "or forget it");
need((await member.call("machine.leave", { device })).error && (await owner.call("push.get", { device })).registered !== false, "a member leaving can't take the owner's phone with it");
const work = (await owner.call("folders")).work;
const git = (...args: string[]) => Bun.spawnSync(["git", "-c", "user.name=t", "-c", "user.email=t@t", ...args], { cwd: `${work}/site` });
git("init", "-q"); await Bun.write(`${work}/site/a.txt`, "one\n"); git("add", "."); git("commit", "-qm", "first");
await Bun.write(`${work}/site/b.txt`, "two\n");
need((await owner.call("sessions.ideas")).ideas.some((i: any) => i.kind === "changes" && i.project === "site"), "the owner gets an idea from changes in a project");
const mi = await member.call("sessions.ideas");
need(Array.isArray(mi.ideas) && !mi.ideas.some((i: any) => i.project === "site"), `a member gets no ideas from a project they never worked in: ${JSON.stringify(mi)}`);
need(!(await owner.call("crew.remove", { mate: "crew:keeper" })).error && (await owner.call("crew.away")).mates.length === 1, "the owner puts a teammate away");
need((await member.call("crew.away")).mates.length === 0, "a member's crew is their own");
const half = await member.call("files.upload", { cwd: `${work}/aurora`, name: "m.bin", size: 4, at: 0, data: "YWI=" });
need(half.upload && !half.done, "a member starts an upload");
need((await owner.call("files.upload", { cwd: `${work}/aurora`, upload: half.upload, name: "m.bin", size: 4, at: 2, data: "Y2Q=" })).error, "nobody else can finish it");
need((await member.call("files.upload", { cwd: `${work}/aurora`, upload: half.upload, name: "m.bin", size: 4, at: 2, data: "Y2Q=" })).done, "the member can");
need((await member.call("machine.logs", { server: true })).error === "Only an admin can read the server's log.", "a member can't read the server's log");
need((await member.call("imports.pick", { tool: "claude", on: false })).error === "Only an admin can bring chats in.", "a member can't pick chats to bring");
need((await member.call("knows.hook_add", { event: "Stop", command: "say hi" })).error === "Only an admin can change this.", "a member can't add hooks");
need((await member.call("usage.limits")).error, "a member can't see plan limits");
need((await member.call("machine.program_stop", { pid: 1 })).error, "a member can't stop a program that isn't theirs");
console.log("All good");
process.exit(0);
