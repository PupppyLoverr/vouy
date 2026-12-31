use std::fmt::Write;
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
    fs::write(PathBuf::from(env::var("OUT_DIR").unwrap()).join("icons.rs"), code).unwrap();
}
