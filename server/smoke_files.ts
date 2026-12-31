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
  const find = async (ok: (v: any) => unknown, what: string) => {
    for (let i = 0; i < 2400; i++) { const v = all.find(ok); if (v) return v; await nap(25); }
    return fail(`never came: ${what}`);
  };
  let id = 0;
  const call = async (op: string, more: object = {}) => {
    const mine = ++id;
    const t = Date.now();
    ws.send(JSON.stringify({ id: mine, op, ...more }));
    const v = await find((v) => v.id === mine, op);
    console.log(`   ${op} ${Date.now() - t} ms`);
    return v.error ? { error: v.error } : v.ok;
  };
  return { all, find, call };
};
const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-files" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
need(key, "paired");
const phone = await open({ do: "hub", key, v: 1 });
await phone.find((v) => "ok" in v, "hello");
const call = phone.call;

const name = `aurora-${Date.now()}`;
const { path } = await call("new_folder", { name });
const sh = (...args: string[]) => need(Bun.spawnSync(args, { cwd: path }).exitCode === 0, args.join(" "));
const card = "use crate::motion::spring;\n\npub struct Card {\n    title: String,\n}\n";
await Bun.write(`${path}/src/ui/card.rs`, card);
await Bun.write(`${path}/src/ui/README.md`, "# ui\n");
await Bun.write(`${path}/.gitignore`, "secret/\n");
await Bun.write(`${path}/secret/login.txt`, "login hidden");
await Bun.write(`${path}/src/ui/empty.png`, Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==", "base64"));
sh("git", "init", "-q", "-b", "main");
sh("git", "config", "user.name", "Sam");
sh("git", "config", "user.email", "sam@example.com");
sh("git", "add", "-A");
sh("git", "commit", "-qm", "first");

const projects = await call("files.projects");
const mine = projects.projects?.find((p: any) => p.name === name);
need(mine?.git && mine.branch === "main" && mine.last > 0, "projects show branch, git and last change");
need((await call("files.project", { path: name })).changed === 0, "a project header says nothing changed");

const read = await call("files.read", { path: `${name}/src/ui/card.rs` });
need(read.text === card && read.language === "rust" && read.changed.length === 0 && read.where === `${name}/src/ui`, "a file reads with its language");
const edited = card.replace("    title: String,\n", "    title: String,\n    pressed: bool,\n");
const saved = await call("files.write", { path: `${name}/src/ui/card.rs`, text: edited, hash: read.hash });
need(saved.hash && saved.hash !== read.hash, "a file is saved");
need((await call("files.write", { path: `${name}/src/ui/card.rs`, text: "x", hash: read.hash })).error?.includes("changed"), "an old version can't overwrite a newer one");
const again = await call("files.read", { path: `${name}/src/ui/card.rs` });
need(JSON.stringify(again.changed) === "[5]", "the changed line is marked");
need((await call("files.write", { path: `${name}/src/ui/new.rs`, text: "fn main() {}\n" })).path, "a new file is made");
need((await call("files.read", { path: `${name}/src/ui/new.rs` })).fresh === true, "a new file is marked new");

const list = await call("files.list", { path: `${name}/src/ui` });
const names = list.items.map((i: any) => i.name);
need(list.project === name && list.crumbs.join("/") === "src/ui", "a folder knows its project and crumbs");
need(list.items.find((i: any) => i.name === "card.rs").changed && !list.items.find((i: any) => i.name === "README.md").changed, "changed files are marked");
need((await call("files.mkdir", { path: `${name}/src/ui`, name: "motion" })).path, "a folder is made");
const after = (await call("files.list", { path: `${name}/src/ui` })).items.map((i: any) => i.name);
need(after[0] === "motion" && names.length + 1 === after.length, "folders come first");
need((await call("files.rename", { path: `${name}/src/ui/new.rs`, name: "fresh.rs" })).path.endsWith("fresh.rs"), "a file is renamed");
need((await call("files.mkdir", { path: `${name}/src/ui`, name: "../x" })).error, "a name with a slash is refused");

const pic = await call("files.picture", { path: `${name}/src/ui/empty.png` });
need(pic.type === "image/png" && pic.limit === 8 * 1024 * 1024 && pic.data.startsWith("iVBOR"), "a picture comes as base64");
need((await call("files.read", { path: `${name}/src/ui/empty.png` })).error, "a picture is not read as text");

const found = await call("files.find", { q: "card", path: name });
need(found.names.some((n: any) => n.name === "card.rs" && n.hit[0] === 0), "a file is found by name");
const text = await call("files.find", { q: "SPRING" });
need(text.texts.some((t: any) => t.name === "card.rs" && t.line === 1 && t.snippet.slice(t.hit[0], t.hit[1]) === "spring"), "a file is found by its text everywhere");
need(!(await call("files.find", { q: "login", path: name })).names.length, "ignored files are not searched");

need((await call("files.read", { path: "../../etc/passwd" })).error, "a path outside the work folder is refused");
need((await call("files.read", { path: "/etc/passwd" })).error, "an absolute path outside is refused");
need((await call("files.list", { path: `${name}/.git` })).error, "the git folder stays closed");
await Bun.write("/tmp/b1run/outside.txt", "topsecret\n");
sh("ln", "-s", "/tmp/b1run/outside.txt", "notes.txt");
need(!(await call("files.find", { q: "topsecret", path: name })).texts.length, "a link out of the project is not searched");
need(!JSON.stringify(await call("git.diff", { path: name, file: "notes.txt" })).includes("topsecret"), "a link out of the project is not shown in a diff");
need((await call("files.read", { path: `${name}/notes.txt` })).error, "a link out of the project can't be opened");
need((await call("files.rename", { path: `${name}/notes.txt`, name: "links.txt" })).path?.endsWith("links.txt"), "a link is renamed itself");
const big = new Uint8Array(1_500_000).map((_, i) => (i * 7) % 251);
const b64 = (b: Uint8Array) => Buffer.from(b).toString("base64");
const one = await call("files.upload", { cwd: `${path}/src`, name: "photo.heic", size: big.length, at: 0, data: b64(big.subarray(0, 1 << 20)) });
need(one.upload && one.got === 1 << 20 && one.done === false, `the first part of a picture arrives: ${JSON.stringify(one).slice(0, 200)}`);
const two = await call("files.upload", { cwd: path, upload: one.upload, name: "photo.heic", size: big.length, at: one.got, data: b64(big.subarray(one.got)) });
need(two.done && two.got === big.length && two.path.endsWith(`${name}/.vouy/uploads/photo.heic`), `the upload finishes in the hidden folder: ${two.path}`);
need(Buffer.compare(Buffer.from(await Bun.file(two.path).arrayBuffer()), Buffer.from(big)) === 0, "the file on the server is the same");
need((await call("files.upload", { cwd: path, upload: one.upload, name: "x", size: 3, at: 0, data: "eHl6" })).error?.includes("not there anymore"), "a finished upload can't be added to");
need((await call("files.upload", { cwd: path, name: "film.mov", size: 70_000_000, at: 0, data: "" })).error === "This file is over 64 MB, too big to send from the phone.", "a file over 64 MB is refused plainly");
need((await call("files.upload", { cwd: "/etc", name: "x", size: 1, at: 0, data: "eA==" })).error, "uploads outside the projects are refused");
const outside = `${path}-outside`;
Bun.spawnSync(["mkdir", "-p", outside]);
const sideways = (await call("new_folder", { name: `${name}-linked` })).path;
Bun.spawnSync(["ln", "-s", outside, `${sideways}/.vouy`]);
need((await call("files.upload", { cwd: sideways, name: "a.png", size: 1, at: 0, data: "eA==" })).error === "Only folders in your projects can take files.", "a project whose hidden folder points out is refused");
need(Bun.spawnSync(["ls", "-A", outside]).stdout.length === 0, "and nothing is written outside");
need((await call("files.upload", { cwd: path, name: "a", size: 4 << 20, at: 0, data: "A".repeat(3 << 20) })).error === "Send the file in parts of at most 1 MB.", "a part over 1 MB is refused");
need((await call("files.upload", { cwd: path, name: "a", size: "4", at: 0, data: "" })).error === "Say how big the file is.", "a size that is not a number is refused");
need((await call("files.upload", { cwd: path, name: "a", size: 3, at: 0, data: 5 })).got === 0, "a part that is not text adds nothing");
const start = await call("files.upload", { cwd: path, name: "same.txt", size: 6, at: 0, data: "" });
const thrice = await Promise.all([1, 2, 3].map(() => call("files.upload", { cwd: path, upload: start.upload, name: "same.txt", size: 6, at: 0, data: "YWJj" })));
need(thrice.every((t: any) => t.got === 3 && !t.done), "the same part sent three times at once lands once");
const last = await call("files.upload", { cwd: path, upload: start.upload, name: "same.txt", size: 6, at: 3, data: "ZGVm" });
need(last.done && (await Bun.file(last.path).text()) === "abcdef", "and the file is whole");
const both = await Promise.all(["eHg=", "eXk="].map((data) => call("files.upload", { cwd: path, name: "same.txt", size: 2, at: 0, data })));
need(new Set([last.path, ...both.map((b: any) => b.path)]).size === 3, "files with the same name never cover each other");
const other = await open({ do: "hub", key, v: 1 });
await other.find((v) => "ok" in v, "hello");
const half = await call("files.upload", { cwd: path, name: "half.bin", size: 4, at: 0, data: "YWI=" });
need((await other.call("files.upload", { cwd: path, upload: half.upload, name: "half.bin", size: 4, at: 2, data: "Y2Q=" })).done, "the same person can finish an upload from a second connection");
Bun.spawnSync(["git", "init", "-q"], { cwd: path });
const status = new TextDecoder().decode(Bun.spawnSync(["git", "status", "--porcelain", "--untracked-files=all"], { cwd: path }).stdout);
need(!status.includes(".vouy/uploads"), "git ignores the uploads folder");
console.log("All good");
process.exit(0);
