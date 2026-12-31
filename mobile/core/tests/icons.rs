use std::path::Path;

fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for f in std::fs::read_dir(dir).unwrap() {
        let path = f.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push((path.display().to_string(), std::fs::read_to_string(&path).unwrap()));
        }
    }
}

#[test]
fn every_icon_exists() {
    let mut all = Vec::new();
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
    let mut missing = Vec::new();
    for (path, text) in &all {
        for call in ["icon(\"", "icon(name, \"", "menu_row(&t, \"", "menu_row(t, \"", "menu_row(&cx.t, \"", "circ(&t, \"", "circ(t, \"", "circ(&cx.t, \"", "row_of(\"", "step(\""] {
            for (at, _) in text.match_indices(call) {
                let name = text[at + call.len()..].split('"').next().unwrap_or_default();
                if name != "back" && !vouy_mobile::ui::shape::has(name) {
                    missing.push(format!("{path}: {name}"));
                }
            }
        }
    }
    assert!(missing.is_empty(), "no such icons: {missing:#?}");
}
