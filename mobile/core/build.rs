use std::fmt::Write;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

fn icons(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    let Ok(list) = fs::read_dir(dir) else { return };
    for entry in list.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            icons(&path, &format!("{prefix}{name}/"), out);
        } else if let Some(stem) = name.strip_suffix(".svg") {
            out.push((format!("{prefix}{stem}"), path));
        }
    }
}

const LICENCES: [(&str, &str); 9] = [
    ("Vouy", "../../LICENSE"),
    ("Geist and Geist Mono", "../../app/assets/licenses/geist-OFL.txt"),
    ("Tabler Icons", "../../app/assets/licenses/tabler-icons-MIT.txt"),
    ("Hugeicons", "../../app/assets/licenses/hugeicons-MIT.txt"),
    ("Lobe Icons", "../../app/assets/licenses/lobehub-icons-MIT.txt"),
    ("Simple Icons", "../../app/assets/licenses/simple-icons-CC0.txt"),
    ("Material Icon Theme", "../../app/assets/licenses/material-icon-theme-MIT.txt"),
    ("Mozilla Public License 2.0, for UniFFI", "../../app/assets/licenses/MPL-2.0.txt"),
    ("", "../../app/assets/licenses/phone-crates.txt"),
];

fn licences(root: &Path) -> Vec<u8> {
    let rule = "=".repeat(72);
    let mut all = String::from("\n");
    for (name, file) in LICENCES {
        let path = root.join(file);
        println!("cargo:rerun-if-changed={}", path.display());
        let words = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n");
        let from = if name.is_empty() { words.find(&rule).unwrap() } else { 0 };
        if !name.is_empty() {
            write!(all, "{rule}\n{name}\n{rule}\n\n").unwrap();
        }
        all.push_str(words[from..].trim_end());
        all.push('\n');
    }
    let mut pack = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    pack.write_all(all.as_bytes()).unwrap();
    pack.finish().unwrap()
}

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let mut all = Vec::new();
    for dir in [root.join("../../app/assets/icons"), root.join("icons")] {
        println!("cargo:rerun-if-changed={}", dir.display());
        let mut found = Vec::new();
        icons(&dir, "", &mut found);
        all.retain(|(name, _): &(String, PathBuf)| !found.iter().any(|(n, _)| n == name));
        all.extend(found);
    }
    all.sort();
    let mut code = String::from("pub static ICONS: &[(&str, &str)] = &[\n");
    for (name, path) in all {
        let path = path.canonicalize().unwrap();
        writeln!(code, "    ({name:?}, include_str!({path:?})),").unwrap();
    }
    code.push_str("];\n");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    fs::write(out.join("icons.rs"), code).unwrap();
    fs::write(out.join("licences.z"), licences(&root)).unwrap();
}
