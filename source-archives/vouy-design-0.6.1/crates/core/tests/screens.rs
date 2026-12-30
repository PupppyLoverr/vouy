//! The set of 30 screens: 15 drawn by the app from its blocks and templates, 15 drawn by Chromium from the pages in
//! `screens/make.js`. Each is rebuilt from its picture and its words, drawn again and compared.
//! `cargo test -p vouy-design-core --test screens -- --ignored --nocapture`

use std::path::Path;

use vouy_design_core::blocks;
use vouy_design_core::doc::{NodeId, NodeKind};
use vouy_design_core::replicate::draft::{Options, Words, draft};
use vouy_design_core::replicate::{Picture, measure, source};
use vouy_design_core::replicate_match as matching;
use vouy_design_core::{Editor, export};

/// Blocks and templates, and which of their frames.
const DRAWN: [(&str, usize); 15] = [
    ("sign-in", 0),
    ("settings", 0),
    ("chat", 0),
    ("form", 0),
    ("list", 0),
    ("card", 0),
    ("dialog", 0),
    ("empty", 0),
    ("pricing", 0),
    ("hero-split", 0),
    ("features", 0),
    ("phone-app", 0),
    ("phone-app", 1),
    ("phone-app", 2),
    ("dashboard", 0),
];

fn frame_screen(id: &str, which: usize) -> (Picture, Vec<Words>) {
    let block = blocks::find(id).unwrap();
    let e = block.document().unwrap();
    let page = e.page();
    let roots = e.doc.get(page).unwrap().children.clone();
    let root = roots[which.min(roots.len() - 1)];
    let origin = e.doc.world_transform(root);
    let back = origin.invert().unwrap();
    let mut words = Vec::new();
    let mut open = vec![root];
    while let Some(id) = open.pop() {
        let n = e.doc.get(id).unwrap();
        if !n.visible {
            continue;
        }
        open.extend(n.children.iter().copied());
        if let NodeKind::Text(t) = &n.kind {
            let m = back * e.doc.world_transform(id);
            let a = m.apply(Default::default());
            words.push(Words { at: [a.x, a.y], size_of_box: Some([n.size.x, n.size.y]), text: t.content.clone(), ..Words::default() });
        }
    }
    words.sort_by(|a, b| (a.at[1], a.at[0]).partial_cmp(&(b.at[1], b.at[0])).unwrap());
    let mut picture = source::decode(export::export_png(&e.doc, root, 1.)).unwrap();
    // A screenshot has no holes.
    for p in picture.image.pixels_mut() {
        let a = u32::from(p[3]);
        for c in 0..3 {
            p[c] = ((u32::from(p[c]) * a + 255 * (255 - a) + 127) / 255) as u8;
        }
        p[3] = 255;
    }
    (source::decode(source::png(&picture.image).unwrap()).unwrap(), words)
}

fn page_screen(dir: &Path, name: &str) -> (Picture, Vec<Words>) {
    let picture = source::decode(std::fs::read(dir.join(format!("{name}.png"))).unwrap()).unwrap();
    let list: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(dir.join(format!("{name}.json"))).unwrap()).unwrap();
    let words = list
        .iter()
        .map(|w| {
            let n: Vec<f32> = w["at"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
            Words { at: [n[0], n[1]], size_of_box: Some([n[2], n[3]]), text: w["text"].as_str().unwrap().into(), ..Words::default() }
        })
        .collect();
    (picture, words)
}

type Maker = Box<dyn Fn() -> (Picture, Vec<Words>)>;

/// Shares of near and of identical pixels.
fn rebuilt(picture: &Picture, words: Vec<Words>) -> (f64, f64, NodeId, Editor) {
    let mut e = Editor::blank("Screen");
    let page = e.page();
    let m = measure(picture);
    let done = draft(&mut e, picture, &m, page, &Options { name: "Screen".into(), words, ..Options::default() }).unwrap();
    let original = matching::Picture::read(&source::png(&picture.image).unwrap()).unwrap();
    let scale = matching::scale_of(&e.doc, done.root, &original).unwrap();
    let made = matching::draw(&e.doc, done.root, scale, original.w, original.h).unwrap();
    let score = matching::score(&original, &made, &original.whole());
    if let Ok(dir) = std::env::var("VOUY_DESIGN_REBUILT") {
        let name = e.doc.get(done.root).map(|_| format!("{}x{}-{:.0}", original.w, original.h, score.near * 100000.)).unwrap();
        std::fs::write(format!("{dir}/{name}-made.png"), export::export_png(&e.doc, done.root, 1.)).unwrap();
        std::fs::write(format!("{dir}/{name}-orig.png"), source::png(&picture.image).unwrap()).unwrap();
    }
    (score.near, score.identical, done.root, e)
}

#[test]
#[ignore = "slow: rebuilds 30 screens"]
fn thirty_screens_rebuilt() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/screens");
    let mut pages: Vec<String> =
        std::fs::read_dir(&dir).unwrap().filter_map(|f| f.unwrap().path().file_name()?.to_str()?.strip_suffix(".png").map(String::from)).collect();
    pages.sort();
    let only = std::env::var("VOUY_DESIGN_SCREEN").unwrap_or_default();
    let all: Vec<(String, Maker)> = DRAWN
        .iter()
        .map(|(id, k)| (format!("app {id} {k}"), Box::new(move || frame_screen(id, *k)) as Maker))
        .chain(pages.iter().map(|n| {
            let (dir, n) = (dir.clone(), n.clone());
            (format!("page {n}"), Box::new(move || page_screen(&dir, &n)) as Maker)
        }))
        .filter(|(n, _)| n.contains(&only))
        .collect();
    let (mut near_sum, mut same_sum) = (0., 0.);
    for (name, make) in &all {
        let (picture, words) = make();
        let (near, same, ..) = rebuilt(&picture, words);
        println!("{name:24} near {:.3}%  identical {:.3}%", near * 100., same * 100.);
        near_sum += near;
        same_sum += same;
    }
    let n = all.len() as f64;
    println!("average of {}: near {:.3}%  identical {:.3}%", all.len(), near_sum / n * 100., same_sum / n * 100.);
    if only.is_empty() {
        assert_eq!(all.len(), 30);
        assert!(near_sum / n > 0.90);
    }
}
