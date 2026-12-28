// Writes the icons named in icons.json to the desktop app's assets. "vouy:x" is
// Vouy's own file x; every other name is one of the Hugeicons set, as in Vouy.
// Usage: node scripts/icons.mjs <folder of an unpacked @iconify-json/hugeicons package>
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const source = process.argv[2];
if (!source) throw new Error("Name the folder of an unpacked @iconify-json/hugeicons package.");
const set = JSON.parse(readFileSync(join(source, "icons.json"), "utf8"));
const wanted = JSON.parse(readFileSync(join(here, "icons.json"), "utf8"));
const vouy = join(here, "../../../app/assets/icons");
const out = join(here, "../crates/desktop/assets/icons");

const body = (name) => set.icons[name]?.body ?? (set.aliases?.[name] && body(set.aliases[name].parent));
const fromSet = (name) => {
  const icon = body(name);
  if (!icon) throw new Error(`${name} is not in the set`);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">${icon}</svg>`;
};
const fromVouy = (name) => readFileSync(join(vouy, `${name}.svg`), "utf8").trim().replace(/ width="1em" height="1em"/, "");
const icons = Object.fromEntries(
  Object.entries(wanted).map(([name, from]) => {
    const drawn = from.startsWith("vouy:") ? fromVouy(from.slice(5)) : fromSet(from);
    return [name, drawn.replace(/stroke-width="1\.(5|65)"/g, 'stroke-width="1.6"')];
  }),
);
// Vouy has no redo: it is its undo, mirrored.
icons.redo = icons.undo.replace(/^(<svg[^>]*>)(.*)<\/svg>$/s, '$1<g transform="matrix(-1 0 0 1 24 0)">$2</g></svg>');

mkdirSync(out, { recursive: true });
for (const name of readdirSync(out)) if (name.endsWith(".svg")) rmSync(join(out, name));
const names = Object.keys(icons).sort();
for (const name of names) writeFileSync(join(out, `${name}.svg`), `${icons[name]}\n`);
const table = names.map((n) => `    ("${n}", include_str!("../assets/icons/${n}.svg")),`).join("\n");
writeFileSync(join(here, "../crates/desktop/src/icon_table.rs"), `// Written by scripts/icons.mjs.\n#[rustfmt::skip]\npub const ICONS: [(&str, &str); ${names.length}] = [\n${table}\n];\n`);
console.log(`${names.length} icons`);
