import { existsSync, mkdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "fs";

const engine = process.env.VOUY_ENGINE ?? "vouy";
const [port, modelPort] = [Number(process.env.PORT ?? 7405), Number(process.env.MODEL_PORT ?? 8405)];
const root = `/tmp/vouy-smoke-studio-${port}`;
rmSync(root, { recursive: true, force: true });
const work = `${root}/work`;
mkdirSync(`${work}/aurora`, { recursive: true });

const fail = (why: string): never => { console.error("FAILED:", why); stop(); process.exit(1); };
const need = (ok: unknown, why: string) => { if (!ok) fail(why); console.log("ok", why); };
const nap = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
setTimeout(() => fail("took over two minutes"), 120_000);

const model = Bun.spawn(["python3", `${import.meta.dir}/smoke_model.py`, String(modelPort), `${root}/model.log`], { stdout: "ignore", stderr: "ignore" });
const server = Bun.spawn([`${import.meta.dir}/target/debug/vouy-server`], {
  env: { ...process.env, VOUY_DATA: `${root}/data`, VOUY_WORK: work, VOUY_LISTEN: `127.0.0.1:${port}`, VOUY_HOST: "127.0.0.1", VOUY_NO_WIZARD: "1", VOUY_ENGINE: engine, VOUY_PROVIDER_URL: `http://127.0.0.1:${modelPort}/v1`, VOUY_PROVIDER_KEY: "test", VOUY_MODEL: "fake-1", ...(process.getuid?.() === 0 ? { VOUY_USER: "0" } : {}) },
  stdout: "pipe", stderr: "pipe",
});
function stop() { try { server.kill(); } catch {} try { model.kill(); } catch {} }
let said = "";
const reader = server.stdout.getReader();
while (!said.includes("vouy://")) { const { value, done } = await reader.read(); if (done) fail("the server did not start"); said += new TextDecoder().decode(value); }
const link = new URL(said.match(/vouy:\/\/\S+/)![0].replace("vouy://", "https://"));

const open = async (hello: object) => {
  const ws = new WebSocket(`wss://${link.host}/`, { tls: { rejectUnauthorized: false } } as any);
  const all: any[] = [];
  ws.onmessage = (m) => { all.push(JSON.parse(String(m.data))); };
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("no connection")); });
  ws.send(JSON.stringify(hello));
  const find = async (ok: (v: any) => unknown, what: string): Promise<any> => {
    for (let i = 0; i < 2400; i++) { const v = all.find(ok); if (v) return v; await nap(25); }
    return fail(`never came: ${what}`);
  };
  let id = 0;
  const call = async (op: string, more: object = {}) => { const mine = ++id; ws.send(JSON.stringify({ id: mine, op, ...more })); const v = await find((v) => v.id === mine, op); return v.error ? { error: v.error } : v.ok; };
  return { ws, all, find, call };
};
const pair = await open({ do: "pair", code: link.searchParams.get("code"), name: "smoke-studio" });
const { key } = await pair.find((v) => v.key || v.error, "a key");
const a = await open({ do: "hub", key, v: 1 });
await a.find((v) => "ok" in v, "hello");

const p = (f: string) => `${work}/aurora/${f}`;
writeFileSync(p("budget-2027.csv"), "Item,Q1,Q2\r\nHosting,420,440\r\n\"Tools, misc\",310,310\r\nTotal,=SUM(B2:B3),=SUM(C2:C3)\r\n");
writeFileSync(p("release-notes.md"), "# Aurora 0.4.2\n\nThis version fixes signing in.\n\n## Before we send it\n- [x] Tests pass\n- [ ] Noor has read it\n");
writeFileSync(p("poster.svg"), `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 1120"><rect width="800" height="1120" fill="#ff5a36"/><text x="60" y="300" fill="#ffe6d5">Open all night</text></svg>`);
const stl = Buffer.alloc(84 + 50);
stl.writeUInt32LE(1, 80);
[[0, 0, 0], [120, 0, 0], [0, 80, 30]].forEach((v, i) => v.forEach((n, j) => stl.writeFloatLE(n, 84 + 12 + i * 12 + j * 4)));
writeFileSync(p("shelf_bracket.stl"), stl);
mkdirSync(`${root}/outside`, { recursive: true });
writeFileSync(`${root}/outside/secret.md`, "# secret\n");
symlinkSync(`${root}/outside/secret.md`, p("link.md"));

const made = await a.call("studio.new", { cwd: `${work}/aurora`, kind: "board", name: "Pricing page" });
need(made.path?.endsWith("pricing-page.vouyboard.json"), "a new whiteboard is made with a file name from its name");
const sheet2 = await a.call("studio.new", { cwd: `${work}/aurora`, kind: "sheet", name: "Bugs to fix" });
need(sheet2.path?.endsWith("bugs-to-fix.csv") && existsSync(sheet2.path), "a new sheet is made");
need((await a.call("studio.new", { cwd: "/etc", kind: "doc" })).error, "nothing is made outside the work folder");

const list = await a.call("studio.list");
const kinds = Object.fromEntries(list.items.map((i: any) => [i.place, i.kind]));
need(kinds["aurora/budget-2027.csv"] === "sheet" && kinds["aurora/release-notes.md"] === "doc" && kinds["aurora/poster.svg"] === "design" && kinds["aurora/shelf_bracket.stl"] === "model" && kinds["aurora/pricing-page.vouyboard.json"] === "board", `the list has every kind ${JSON.stringify(kinds)}`);
const budgetRow = list.items.find((i: any) => i.place === "aurora/budget-2027.csv");
need(budgetRow.name === "Budget 2027" && budgetRow.preview.cells[3][1] === "730", "a sheet preview shows worked-out values");
need(list.items.find((i: any) => i.kind === "board").name === "Pricing page", "a board is named by its title");
need((await a.call("studio.list", { kind: "model" })).items.every((i: any) => i.kind === "model"), "the list can be narrowed to one kind");

let sheet = await a.call("studio.read", { path: p("budget-2027.csv") });
need(sheet.text[3][2] === "=SUM(C2:C3)" && sheet.shown[3][2] === "750" && sheet.stamp, "a sheet reads with formulas and results");
const stale = sheet.stamp;
sheet = await a.call("studio.edit", { path: p("budget-2027.csv"), stamp: sheet.stamp, cell: "C2", text: "500" });
need(sheet.shown[3][2] === "810", "a cell change works the formulas out again");
need(readFileSync(p("budget-2027.csv"), "utf8") === "Item,Q1,Q2\r\nHosting,420,500\r\n\"Tools, misc\",310,310\r\nTotal,=SUM(B2:B3),=SUM(C2:C3)\r\n", "the rest of the file is untouched");
need((await a.call("studio.edit", { path: p("budget-2027.csv"), stamp: stale, cell: "A1", text: "x" })).error === "This changed on the computer. Open it again.", "an old stamp is refused");
need((await a.call("studio.edit", { path: p("budget-2027.csv"), cell: "A1", text: "x" })).error === "Open it again before you change it.", "an edit without a stamp is refused");
sheet = await a.call("studio.edit", { path: p("budget-2027.csv"), stamp: sheet.stamp, insert_row: 3, cells: [{ cell: "A3", text: "Travel" }, { cell: "B3", text: "90" }, { cell: "C3", text: "15" }] });
need(sheet.rows === 5 && sheet.text[4][1] === "=SUM(B2:B4)" && sheet.shown[4][1] === "820", "a row is added with its cells in one edit, and the total follows");
sheet = await a.call("studio.edit", { path: p("budget-2027.csv"), stamp: sheet.stamp, sort: { col: "B" } });
need(readFileSync(p("budget-2027.csv"), "utf8") === "Item,Q1,Q2\r\nTravel,90,15\r\n\"Tools, misc\",310,310\r\nHosting,420,500\r\nTotal,=SUM(B2:B4),=SUM(C2:C4)\r\n", "a sort is written to the file, the head and total stay");
sheet = await a.call("studio.edit", { path: p("budget-2027.csv"), stamp: sheet.stamp, delete_row: 2 });
need(sheet.rows === 4 && sheet.text[3][2] === "=SUM(C2:C3)" && sheet.shown[3][2] === "810", "a row is deleted and the total shrinks");
need((await a.call("studio.edit", { path: p("budget-2027.csv"), stamp: sheet.stamp, delete_row: 9 })).error, "a row that is not there can't be deleted");
need((await a.call("studio.edit", { path: p("budget-2027.csv"), stamp: sheet.stamp, delete_row: 2, count: -3 })).error, "a wrong count of rows is refused");
need((await a.call("studio.edit", { path: p("budget-2027.csv"), stamp: sheet.stamp, cells: [] })).error, "an edit with no cells is refused");

let doc = await a.call("studio.read", { path: p("release-notes.md") });
const box = doc.blocks.find((b: any) => b.type === "check" && !b.done);
doc = await a.call("studio.edit", { path: p("release-notes.md"), stamp: doc.stamp, line: box.line, done: true });
need(doc.blocks.filter((b: any) => b.type === "check").every((b: any) => b.done) && readFileSync(p("release-notes.md"), "utf8").includes("- [x] Noor has read it"), "a checklist item can be ticked");

let board = await a.call("studio.read", { path: made.path });
board = await a.call("studio.edit", { path: made.path, stamp: board.stamp, add: [{ id: "a", kind: "note", x: 44, y: 244, text: "Read the old page", color: "yellow" }, { id: "b", kind: "box", x: 400, y: 300, color: "blue" }, { kind: "arrow", from: "a", to: "b" }, { kind: "pen", points: [[90, 700], [60, 900]] }] });
need(board.items.length === 4 && board.items[0].hex === "#e8c04a", "notes, boxes, arrows and strokes can be added");
board = await a.call("studio.edit", { path: made.path, stamp: board.stamp, change: [{ id: "a", x: 60, text: "Moved" }], remove: ["b"] });
need(board.items.length === 3 && board.items[0].x === 60 && board.items[0].text === "Moved", "a note can be moved, changed and removed");
const desk = JSON.parse(readFileSync(made.path, "utf8"));
need(desk.type === "vouyboard" && desk.version === 1 && desk.title === "Pricing page" && desk.items.length === 3, "the board file stays in the desktop's shape");
const svgOut = await a.call("studio.export", { path: made.path, as: "svg" });
need(svgOut.mime === "image/svg+xml" && Buffer.from(svgOut.data, "base64").toString().includes("<svg"), "a board exports as a picture");

let design = await a.call("studio.read", { path: p("poster.svg") });
need(design.layers.length === 2 && design.layers[1].text === "Open all night" && design.width === 800, "a design reads as layers");
design = await a.call("studio.edit", { path: p("poster.svg"), stamp: design.stamp, layer: 1, text: "Open late", fill: "#ffffff" });
need(design.layers[1].text === "Open late" && design.layers[1].fill === "#ffffff", "a design's words and colour change");

const m = await a.call("studio.read", { path: p("shelf_bracket.stl") });
need(m.triangles === 1 && JSON.stringify(m.size) === "[120,80,30]" && m.mesh.indices.length === 3, "a model reads as triangles");
need(Array.isArray(m.parts) && m.parts.length === 0, "a model of one piece has no parts to pick");
writeFileSync(p("stand.obj"), "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\no Base\nf 1 2 3\nf 1 2 4\no Arm\nf 2 3 4\n");
const parts = (await a.call("studio.read", { path: p("stand.obj") })).parts;
need(JSON.stringify(parts) === JSON.stringify([{ name: "Base", from: 0, to: 2 }, { name: "Arm", from: 2, to: 3 }]), `a model's named pieces are its parts ${JSON.stringify(parts)}`);
const csv = await a.call("studio.export", { path: p("budget-2027.csv"), as: "csv" });
need(Buffer.from(csv.data, "base64").toString().startsWith("Item,Q1,Q2"), "a sheet exports as csv");

need((await a.call("studio.read", { path: "/etc/passwd" })).error, "a file outside the work folder can't be read");
need((await a.call("studio.read", { path: p("link.md") })).error, "a link that leads outside can't be read");
need((await a.call("studio.read", { path: p("../../outside/secret.md") })).error, "a path that climbs out can't be read");

const pages = await a.call("sessions.pages");
need(pages.tables.some((t: any) => t.path === sheet2.path && t.by === "You"), "a sheet made on the phone shows in Pages as yours");

console.log("all studio checks passed");
stop();
process.exit(0);
