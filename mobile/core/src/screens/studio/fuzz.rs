use std::time::{Duration, Instant};

use serde_json::json;

use super::{calc, design, doc, model};
use crate::safe::Dice;

#[test]
fn sheets_pictures_docs_and_models_stand_fuzzing() {
    let started = Instant::now();
    let mut d = Dice::new(5);
    let bits = ["=", "SUM(", "A1", ":", "B", "9", ")", "(", "-", "+", "*", "/", ",", "1", ".", "$", "AVERAGE(", "Z", "ZZZ99", " ", "é"];
    for _ in 0..300 {
        let rows: Vec<Vec<String>> = (0..1 + d.below(5)).map(|_| (0..1 + d.below(5)).map(|_| d.text(&bits, 12)).collect()).collect();
        let _ = calc::work(&rows);
        let _ = calc::parse_cell(&d.text(&bits, 6));
        let _ = calc::pretty(&d.text(&bits, 8));
    }
    let svg = r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><g fill="#f00"><rect x="1" y="2" width="30" height="40" rx="3"/><text x="4" y="50" font-size="12">Hi <tspan>there</tspan></text><circle cx="5" cy="5" r="4"/><path d="M0 0 L10 10 Z"/></g></svg>"##;
    for _ in 0..300 {
        let _ = design::read(&d.mutate(svg));
    }
    let laughs = format!("<!DOCTYPE s [<!ENTITY a \"aaaaaaaaaa\">{}]><svg><text>&j;</text></svg>", (b'b'..=b'j').map(|c| { let p = (c - 1) as char; format!("<!ENTITY {} \"{}\">", c as char, format!("&{p};").repeat(10)) }).collect::<String>());
    let t = Instant::now();
    let _ = design::read(&laughs);
    let deep = format!("<svg>{}{}</svg>", "<g>".repeat(3000), "</g>".repeat(3000));
    let kept = std::thread::Builder::new().stack_size(512 << 10).spawn(move || design::read(&deep).layers.len()).map(|h| h.join().is_ok());
    assert!(matches!(kept, Ok(true)));
    assert!(t.elapsed() < Duration::from_millis(500), "{:?}", t.elapsed());
    let text = "# Title\n\n- [ ] one\n- [x] two\n1. three\n> quote\n![p](https://x.y/p.png)\n---\nplain words\n";
    for _ in 0..300 {
        let m = d.mutate(text);
        let blocks = doc::parse(&m);
        let _ = doc::rebuild(&m, d.below(20), "new");
        assert!(blocks.len() <= m.split('\n').count());
    }
    let cam = model::Cam::default();
    for _ in 0..200 {
        let p: Vec<f32> = (0..d.below(40)).map(|_| match d.below(6) { 0 => f32::NAN, 1 => f32::INFINITY, _ => (d.below(2000) as f32) - 1000. }).collect();
        let i: Vec<u32> = (0..d.below(40)).map(|_| if d.below(5) == 0 { u32::MAX } else { d.below(16) as u32 }).collect();
        let m = model::Mesh { p: &p, i: &i };
        let _ = model::parts(&m);
        let _ = model::hollows(&m);
        let _ = model::render(&crate::app::DARK, &m, &cam, 300., 300., Some(d.below(9)), &model::Marks::default());
        let _ = model::split(&p, &i);
        let _ = model::preview(&json!({"size": [d.below(3), "x", null]}), 100., 100.);
        let _ = model::sizes(&p, "mm");
    }
    assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
}
