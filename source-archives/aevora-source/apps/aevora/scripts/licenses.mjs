// Writes the license texts of every crate in the program to one file.
// Usage: node scripts/licenses.mjs [output] [target]
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const root = join(dirname(new URL(import.meta.url).pathname), "..");
const output = process.argv[2] ?? join(root, "target/third-party.txt");
const cargo = (...args) => execFileSync("cargo", args, { cwd: root, maxBuffer: 1 << 28, encoding: "utf8" });

const target = process.argv[3] ?? /host: (\S+)/.exec(execFileSync("rustc", ["-vV"], { encoding: "utf8" }))[1];
const metadata = JSON.parse(cargo("metadata", "--format-version", "1", "--locked", "--filter-platform", target));
const tree = cargo("tree", "-p", "desktop", "-e", "normal", "--prefix", "none", "--format", "{p}", "--target", target);
const used = new Set(tree.split("\n").map((line) => line.split(" ").slice(0, 2).join(" ").replace(" v", " ")));

const texts = new Map();
const missing = [];
for (const crate of metadata.packages) {
  const name = `${crate.name} ${crate.version}`;
  if (!crate.source || !used.has(name)) continue;
  const folder = dirname(crate.manifest_path);
  const files = readdirSync(folder).filter((file) => /^(licen[sc]e|copying|notice|unlicense)/i.test(file)).sort();
  const line = `${name} (${crate.license ?? "see its text"})`;
  if (!files.length) missing.push(line);
  for (const file of files) {
    let text;
    try {
      text = readFileSync(join(folder, file), "utf8").replace(/\r/g, "").trim();
    } catch {
      continue;
    }
    texts.set(text, [...(texts.get(text) ?? []), line]);
  }
}

const rule = "=".repeat(78);
const parts = [...texts].map(([text, crates]) => `${rule}\n${[...new Set(crates)].sort().join("\n")}\n${rule}\n\n${text}\n`);
const rest = missing.length ? `${rule}\nCrates that name a license but ship no text\n${rule}\n\n${missing.sort().join("\n")}\n` : "";
writeFileSync(output, `Libraries in this program and their licenses.\n\n${parts.sort().join("\n")}\n${rest}`);

const licenses = new Map();
for (const crate of metadata.packages) {
  if (crate.source && used.has(`${crate.name} ${crate.version}`)) {
    licenses.set(crate.license, (licenses.get(crate.license) ?? 0) + 1);
  }
}
console.log(output);
for (const [license, count] of [...licenses].sort((a, b) => b[1] - a[1])) console.log(`${count}\t${license}`);
