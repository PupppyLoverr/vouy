//! nexi-s2 CLI: decision inference for computer-use loops.
//!
//! Usage: nexi-s2 <model.bin> <goal> <candidates.json>
//!   candidates.json: [{"id":"...","action":"click","label":"Save"}, ...]
//! Output: one JSON line {"choice":2,"candidate":"mi-save","abstain_prob":0.01,
//!   "abstained":false,"probs":[...],"ms":1.2}
//! Exit 2 when abstaining (scriptable), 0 otherwise, 1 on error.

use std::time::Instant;

fn json_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}

/// minimal JSON parse for the fixed candidate shape — no dependencies
fn parse_candidates(json: &str) -> Result<Vec<(String, String, String)>, String> {
    let mut out = Vec::new();
    fn field(obj: &str, key: &str) -> Option<String> {
        let pat = format!("\"{}\":", key);
        let p = obj.find(&pat)?;
        let rest0 = &obj[p + pat.len()..];
        let rest = rest0.trim_start();
        if !rest.starts_with('"') { return None; }
        let rest = &rest[1..];
        let mut end = 0;
        let bytes = rest.as_bytes();
        while end < bytes.len() {
            if bytes[end] == b'"' && (end == 0 || bytes[end - 1] != b'\\') { break; }
            end += 1;
        }
        Some(rest[..end].replace("\\\"", "\"").replace("\\\\", "\\"))
    }
    let mut rest = json;
    while let Some(p) = rest.find('{') {
        let depth_scan = &rest[p..];
        let mut depth = 0i32;
        let mut end = 0;
        for (i, c) in depth_scan.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 { end = i + 1; break; }
                }
                _ => {}
            }
        }
        if end == 0 { return Err("unbalanced braces".into()); }
        let obj = &depth_scan[..end];
        let id = field(obj, "id").unwrap_or_default();
        let action = field(obj, "action").unwrap_or_else(|| "click".into());
        let label = field(obj, "label").unwrap_or_default();
        out.push((id, action, label));
        rest = &depth_scan[end..];
    }
    if out.is_empty() { return Err("no candidates parsed".into()); }
    Ok(out)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: nexi-s2 <model.bin> <goal> <candidates.json>");
        std::process::exit(1);
    }
    let model = match nexi_s2::Model::load_file(std::path::Path::new(&args[1])) {
        Ok(m) => m,
        Err(e) => { eprintln!("load: {}", e); std::process::exit(1); }
    };
    let cands = match parse_candidates(&args[3]) {
        Ok(c) => c,
        Err(e) => { eprintln!("parse: {}", e); std::process::exit(1); }
    };
    let pairs: Vec<(&str, &str)> = cands.iter().map(|(_, a, l)| (a.as_str(), l.as_str())).collect();
    let t = Instant::now();
    let d = match model.decide(&args[2], &pairs) {
        Ok(d) => d,
        Err(e) => { eprintln!("decide: {}", e); std::process::exit(1); }
    };
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    let probs: Vec<String> = d.probs.iter().map(|p| format!("{:.4}", p)).collect();
    let (choice_json, cand_json) = match d.choice() {
        Some(i) => (i.to_string(), format!("\"{}\"", json_escape(&cands[i].0))),
        None => ("null".into(), "null".into()),
    };
    println!("{{\"choice\":{},\"candidate\":{},\"abstain_prob\":{:.4},\"abstained\":{},\"probs\":[{}],\"ms\":{:.2}}}",
        choice_json, cand_json, d.abstain_prob, d.abstained(), probs.join(","), ms);
    std::process::exit(if d.abstained() { 2 } else { 0 });
}
