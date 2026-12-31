import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const here = dirname(new URL(import.meta.url).pathname);
const target = process.env.LICENSE_TARGET ?? "aarch64-apple-ios";
const check = process.argv.includes("--check");
const write = process.argv.includes("--write");

const ok = new Set([
  "MIT",
  "Apache-2.0",
  "Apache-2.0 WITH LLVM-exception",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "ISC",
  "Zlib",
  "Unicode-3.0",
  "Unicode-DFS-2016",
  "CDLA-Permissive-2.0",
  "0BSD",
  "Unlicense",
  "CC0-1.0",
  "BSL-1.0",
]);

const care: Record<string, string> = {
  "MPL-2.0": "file level copyleft: name the crate and where its source is, and send changes to its files back as MPL",
};

type Dep = { pkg: string; dep_kinds: { kind: string | null; target: string | null }[] };
type Node = { id: string; deps: Dep[] };
type Pkg = { id: string; name: string; version: string; license: string | null; license_file: string | null; manifest_path: string; targets: { kind: string[] }[] };

function meta(dir: string) {
  const run = spawnSync("cargo", ["metadata", "--format-version", "1", "--locked", "--filter-platform", target], { cwd: dir, encoding: "utf8", maxBuffer: 64 << 20 });
  if (run.status !== 0) throw new Error(run.stderr);
  return JSON.parse(run.stdout) as { packages: Pkg[]; resolve: { root: string; nodes: Node[] } };
}

function fits(expr: string): boolean {
  const e = expr.replace(/\//g, " OR ").trim();
  const or = split(e, " OR ");
  if (or.length > 1) return or.some(fits);
  const and = split(e, " AND ");
  if (and.length > 1) return and.every(fits);
  const bare = e.replace(/^\((.*)\)$/, "$1").trim();
  if (bare !== e) return fits(bare);
  return ok.has(bare) || bare in care;
}

function split(e: string, word: string): string[] {
  const out: string[] = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < e.length; i++) {
    if (e[i] === "(") depth++;
    if (e[i] === ")") depth--;
    if (depth === 0 && e.startsWith(word, i)) {
      out.push(e.slice(start, i).trim());
      start = i + word.length;
    }
  }
  out.push(e.slice(start).trim());
  return out.filter(Boolean);
}

function shipped(dir: string) {
  const m = meta(dir);
  const pkgs = new Map(m.packages.map((p) => [p.id, p]));
  const nodes = new Map(m.resolve.nodes.map((n) => [n.id, n]));
  const seen = new Set<string>();
  const walk = (id: string) => {
    if (seen.has(id)) return;
    seen.add(id);
    for (const d of nodes.get(id)?.deps ?? []) {
      if (!d.dep_kinds.some((k) => k.kind === null)) continue;
      const p = pkgs.get(d.pkg);
      if (p?.targets.some((t) => t.kind.includes("proc-macro"))) continue;
      walk(d.pkg);
    }
  };
  walk(m.resolve.root);
  seen.delete(m.resolve.root);
  return [...seen].map((id) => pkgs.get(id)!).sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
}

function texts(p: Pkg): string[] {
  const dir = dirname(p.manifest_path);
  const names = new Set<string>();
  if (p.license_file) names.add(p.license_file);
  try {
    for (const f of readdirSync(dir)) if (/^(licen[cs]e|copying|notice)/i.test(f)) names.add(f);
  } catch {
    return [];
  }
  const out: string[] = [];
  for (const f of [...names].sort()) {
    try {
      out.push(readFileSync(join(dir, f), "utf8").trim());
    } catch {}
  }
  return out;
}

function notices(list: Pkg[]): string {
  const groups = new Map<string, [string, string]>();
  for (const p of list) {
    for (const t of texts(p)) {
      const key = t.replace(/\s+/g, " ");
      const had = groups.get(key);
      groups.set(key, had ? [had[0], `${had[1]}, ${p.name} ${p.version}`] : [t, `${p.name} ${p.version}`]);
    }
  }
  const head = [
    "Open source parts of the Vouy phone app",
    "",
    "Made by mobile/licenses.ts --write from mobile/core/Cargo.lock. Do not edit by hand.",
    "",
    "Rust crates built into the app, with the licence each one names:",
    "",
    ...list.map((p) => `${p.name} ${p.version}: ${p.license ?? "see its licence file"}`),
    "",
    "The uniffi crates are under the Mozilla Public License 2.0. Their source is at https://github.com/mozilla/uniffi-rs and on crates.io. The licence text is in MPL-2.0.txt next to this file.",
    "taffy is under the MIT licence; its text is at https://github.com/DioxusLabs/taffy.",
    "",
    "Licence texts as shipped with each crate:",
  ];
  const body = [...groups.values()].map(([t, who]) => `\n${"=".repeat(72)}\n${who}\n${"=".repeat(72)}\n\n${t}`);
  return `${head.join("\n")}\n${body.join("\n")}\n`;
}

function licenceFile(p: Pkg): boolean {
  return texts(p).length > 0;
}

const list = shipped(join(here, "core"));
const bad: string[] = [];
const careful: string[] = [];
const noText: string[] = [];
for (const p of list) {
  const lic = p.license ?? (p.license_file ? `see ${p.license_file}` : "none");
  const good = p.license ? fits(p.license) : false;
  if (!good) bad.push(`${p.name} ${p.version}: ${lic}`);
  else if (p.license && p.license in care) careful.push(`${p.name} ${p.version}: ${p.license}, ${care[p.license]}`);
  if (!licenceFile(p)) noText.push(`${p.name} ${p.version}`);
  if (!check) console.log(`${p.name}\t${p.version}\t${lic}`);
}

if (write) writeFileSync(join(here, "..", "app", "assets", "licenses", "phone-crates.txt"), notices(list));

const assets = join(here, "..", "app", "assets");
const ofl = readFileSync(join(assets, "licenses", "geist-OFL.txt"), "utf8");
if (!/SIL OPEN FONT LICENSE/i.test(ofl)) bad.push("Geist fonts: geist-OFL.txt does not hold the OFL");

const phone = readFileSync(join(assets, "licenses", "phone.txt"), "utf8");
for (const f of readdirSync(join(assets, "fonts"))) {
  const family = f.replace(/\.(ttf|otf)$/i, "").replace(/-.*$/, "").replace(/([a-z])([A-Z])/g, "$1 $2");
  if (!phone.includes(family)) bad.push(`font ${f}: phone.txt does not name ${family}`);
}
for (const [root, shown] of [[join(assets, "icons"), "app/assets/icons"], [join(here, "core", "icons"), "mobile/core/icons"]]) {
  for (const d of readdirSync(root, { withFileTypes: true })) {
    if (d.isDirectory() && !phone.includes(`${shown}/${d.name}`)) bad.push(`icons in ${shown}/${d.name}: not in phone.txt`);
  }
}
for (const name of new Set(phone.match(/(?<![\w/.-])[\w.-]+\.txt/g) ?? [])) {
  try {
    readFileSync(join(assets, "licenses", name));
  } catch {
    bad.push(`phone.txt names ${name}, which is not in app/assets/licenses`);
  }
}

console.error(`${list.length} crates ship in the phone app for ${target}.`);
if (careful.length) console.error(`Fit, with a duty:\n  ${careful.join("\n  ")}`);
if (noText.length) console.error(`No licence file in the crate folder (take the text from the licence named): ${noText.join(", ")}`);
if (bad.length) {
  console.error(`Does not fit:\n  ${bad.join("\n  ")}`);
  process.exit(1);
}
console.error("Every licence fits.");
