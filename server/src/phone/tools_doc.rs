use std::io::Write;
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

use super::media::file_name;

const MOST: usize = 4 << 20;

pub fn run(args: &Value, base: &Path) -> Result<String, String> {
    let format = args["format"].as_str().unwrap_or("markdown").to_ascii_lowercase();
    let title = args["title"].as_str().unwrap_or("Untitled").trim();
    let content = args["content"].as_str().unwrap_or("");
    let target = match args["output_path"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => inside(base, p)?,
        None => {
            let ext = match format.as_str() {
                "markdown" | "md" => "md",
                "html" | "presentation" | "slides" => "html",
                "csv" | "spreadsheet" => "csv",
                "svg" | "chart" => "svg",
                "3d" | "obj" => "obj",
                "json" => "json",
                _ => "txt",
            };
            base.join(file_name(title, ext))
        }
    };
    let rendered = match format.as_str() {
        "presentation" | "slides" => slides(title, content, args),
        "chart" | "svg" if !content.trim_start().starts_with("<svg") => chart(title, args),
        "3d" | "obj" if content.trim().is_empty() => cube(title),
        _ => content.to_string(),
    };
    if rendered.len() > MOST {
        return Err("That document is over 4 MB, too big to write from a task here.".into());
    }
    write(&target, rendered.as_bytes())?;
    Ok(json!({"status": "ok", "format": format, "title": title, "path": target.display().to_string(), "bytes": rendered.len()}).to_string())
}

fn inside(base: &Path, raw: &str) -> Result<PathBuf, String> {
    let raw = PathBuf::from(raw);
    if raw.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("output_path cannot contain parent directory ('..') traversal".into());
    }
    let candidate = if raw.is_absolute() { raw } else { base.join(raw) };
    let parent = candidate.parent().ok_or("Invalid output_path")?;
    let name = candidate.file_name().ok_or("Invalid output filename")?;
    let mut real = base.to_path_buf();
    let rest = parent.strip_prefix(base).map_err(|_| format!("output_path must stay inside workspace '{}'", base.display()))?;
    if rest.join(name).components().any(|c| c.as_os_str().eq_ignore_ascii_case(".git")) {
        return Err("output_path cannot be inside .git".into());
    }
    for part in rest.components() {
        real.push(part);
        match real.symlink_metadata() {
            Ok(m) if m.file_type().is_symlink() => return Err("output_path goes through a link".into()),
            Ok(m) if !m.is_dir() => return Err("output_path goes through a file".into()),
            Ok(_) => {}
            Err(_) => std::fs::create_dir(&real).map_err(|e| e.to_string())?,
        }
    }
    let target = real.join(name);
    if target.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("output_path is a link to another file".into());
    }
    Ok(target)
}

fn write(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let dir = target.parent().ok_or("Invalid output_path")?;
    let temp = dir.join(format!(".{name}.vouy-{}", std::process::id()));
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp).map_err(|e| format!("Could not write {}: {e}", target.display()))?;
    let done = f.write_all(bytes).and_then(|()| f.sync_all()).and_then(|()| std::fs::rename(&temp, target));
    done.map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("Could not write {}: {e}", target.display())
    })
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn slides(title: &str, markdown: &str, args: &Value) -> String {
    let mut all: Vec<String> = Vec::new();
    for s in args["slides"].as_array().into_iter().flatten() {
        let head = escape(s["title"].as_str().unwrap_or(""));
        let body = escape(s["body"].as_str().unwrap_or("")).replace('\n', "<br/>");
        all.push(format!("<section class=\"slide\"><h1>{head}</h1><p>{body}</p></section>"));
    }
    if all.is_empty() {
        for chunk in markdown.split("\n---") {
            let clean = chunk.trim();
            if clean.is_empty() {
                continue;
            }
            let mut lines = clean.lines();
            let heading = lines.next().unwrap_or("").trim_start_matches('#').trim();
            let rest: Vec<String> = lines.map(|l| format!("<p>{}</p>", escape(l.trim()))).collect();
            all.push(format!("<section class=\"slide\"><h1>{}</h1>{}</section>", escape(heading), rest.join("")));
        }
    }
    if all.is_empty() {
        all.push(format!("<section class=\"slide\"><h1>{}</h1></section>", escape(title)));
    }
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"/><title>{}</title>\
<style>body{{margin:0;font-family:system-ui,-apple-system,sans-serif;background:#0e0f12;color:#f4f4f5;display:grid;place-items:center;min-height:100vh}}\
.slide{{display:none;max-width:860px;width:90vw;padding:48px;border-radius:16px;background:#17191f;border:1px solid #2a2d36}}\
.slide.active{{display:block}}h1{{font-size:2.2rem;margin:0 0 1rem}}p{{font-size:1.15rem;line-height:1.65;color:#d4d4d8}}\
.hud{{position:fixed;bottom:20px;right:24px;font-size:13px;color:#a1a1aa}}</style></head><body>\
{}<div class=\"hud\" id=\"hud\"></div>\
<script>const s=[...document.querySelectorAll('.slide')];let i=0;\
function show(n){{i=(n+s.length)%s.length;s.forEach((e,k)=>e.classList.toggle('active',k===i));document.getElementById('hud').textContent=`${{i+1}} / ${{s.length}} (←/→)`;}}\
document.addEventListener('keydown',e=>{{if(e.key==='ArrowRight'||e.key===' ')show(i+1);if(e.key==='ArrowLeft')show(i-1);}});show(0);</script></body></html>",
        escape(title),
        all.join("\n")
    )
}

fn chart(title: &str, args: &Value) -> String {
    let data: Vec<&Value> = args["data"].as_array().into_iter().flatten().take(200).collect();
    let max = data.iter().filter_map(|d| d["value"].as_f64()).fold(1.0_f64, f64::max);
    let (width, height) = (640usize, 340usize);
    let bar = ((width - 100) / data.len().max(1)).clamp(24, 90);
    let mut bars = String::new();
    for (i, item) in data.iter().enumerate() {
        let label = escape(item["label"].as_str().unwrap_or(""));
        let val = item["value"].as_f64().unwrap_or(0.0).max(0.0);
        let h = ((val / max) * 200.0) as usize;
        let x = 60 + i * (bar + 16);
        let y = 260usize.saturating_sub(h);
        bars.push_str(&format!(
            "<rect x=\"{x}\" y=\"{y}\" width=\"{bar}\" height=\"{h}\" rx=\"6\" fill=\"#3b82f6\"/>\
             <text x=\"{}\" y=\"{}\" text-anchor=\"middle\" fill=\"#e4e4e7\" font-size=\"12\">{val:.1}</text>\
             <text x=\"{}\" y=\"284\" text-anchor=\"middle\" fill=\"#a1a1aa\" font-size=\"12\">{label}</text>",
            x + bar / 2,
            y.saturating_sub(6),
            x + bar / 2
        ));
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\">\
         <rect width=\"100%\" height=\"100%\" fill=\"#111216\" rx=\"12\"/>\
         <text x=\"32\" y=\"36\" fill=\"#f4f4f5\" font-family=\"system-ui\" font-size=\"18\" font-weight=\"600\">{}</text>\
         {bars}</svg>",
        escape(title)
    )
}

fn cube(title: &str) -> String {
    format!(
        "# {title}\no Mesh\nv -1 -1 1\nv 1 -1 1\nv 1 1 1\nv -1 1 1\nv -1 -1 -1\nv 1 -1 -1\nv 1 1 -1\nv -1 1 -1\n\
         f 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 5 1 4 8\n"
    )
}

#[cfg(test)]
mod tests {
    use super::super::tests::temp;
    use super::*;

    #[test]
    fn slides_and_charts_are_real_files() {
        let (_, cwd) = temp("doc");
        let v: Value = serde_json::from_str(&run(&json!({"format": "presentation", "title": "Release 0.4.2", "content": "# One\nShip\n---\n# Two\nCheck"}), &cwd).unwrap()).unwrap();
        let html = std::fs::read_to_string(v["path"].as_str().unwrap()).unwrap();
        assert!(html.contains("Release 0.4.2") && html.contains("Two"));
        let c: Value = serde_json::from_str(&run(&json!({"format": "chart", "title": "Tokens", "data": [{"label": "Before", "value": 6500}]}), &cwd).unwrap()).unwrap();
        assert!(std::fs::read_to_string(c["path"].as_str().unwrap()).unwrap().contains("6500.0"));
        let n: Value = serde_json::from_str(&run(&json!({"format": "markdown", "title": "t", "content": "hi", "output_path": "notes/plan.md"}), &cwd).unwrap()).unwrap();
        assert_eq!(n["path"], cwd.join("notes/plan.md").display().to_string());
    }

    #[cfg(unix)]
    #[test]
    fn a_document_never_leaves_the_folder_or_enters_git() {
        let (_, cwd) = temp("docout");
        let outside = cwd.parent().unwrap().join("outside");
        std::fs::write(&outside, "safe").unwrap();
        std::fs::create_dir_all(cwd.join(".git/hooks")).unwrap();
        std::os::unix::fs::symlink(&outside, cwd.join("link.md")).unwrap();
        std::os::unix::fs::symlink(cwd.parent().unwrap(), cwd.join("up")).unwrap();
        for path in ["link.md", ".git/hooks/post-commit", ".GIT/config", "../outside", "/etc/passwd", "up/outside", "up/new.md"] {
            assert!(run(&json!({"format": "markdown", "title": "t", "content": "bad", "output_path": path}), &cwd).is_err(), "{path}");
        }
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "safe");
        assert!(!cwd.parent().unwrap().join("new.md").exists());
    }

    #[test]
    fn a_huge_document_is_refused() {
        let (_, cwd) = temp("dochuge");
        assert!(run(&json!({"format": "markdown", "title": "t", "content": "a".repeat(MOST + 1)}), &cwd).unwrap_err().contains("4 MB"));
    }
}
