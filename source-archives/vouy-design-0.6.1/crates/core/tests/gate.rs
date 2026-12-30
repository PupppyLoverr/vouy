//! Fails when speed or memory got more than a tenth worse than what was recorded on this machine.
//! `packaging/gate.sh` records an earlier commit and checks this one against it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use vouy_design_core::Editor;
use vouy_design_core::doc::{Color, Document, GlassEffect, Node, NodeId, Paint, Rect, TextStyle, Vec2};
use vouy_design_core::file;
use vouy_design_core::render::{TileBudget, TileCache, Viewport};

struct Counted;

static USED: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call goes to the system allocator as it is.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        PEAK.fetch_max(USED.fetch_add(l.size(), Relaxed) + l.size(), Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        USED.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static ALLOCATOR: Counted = Counted;

const SIZE: (u32, u32) = (2560, 1760);
/// Differences smaller than this are the clock, not the program.
const NOISE_MS: f64 = 2.0;

fn cards(count: usize) -> Document {
    let mut doc = Document::new("gate");
    let page = doc.add_page("Page 1");
    let wide = ((count / 4) as f32).sqrt().ceil() as usize;
    for i in 0..count / 4 {
        let card = doc.alloc_id();
        let at = Rect::new((i % wide) as f32 * 260., (i / wide) as f32 * 180., 240., 160.);
        doc.insert(page, Node::frame(card, at)).unwrap();
        for part in 0..3 {
            let id = doc.alloc_id();
            let mut n = match part {
                0 => Node::text(id, Rect::new(16., 16., 150., 20.), format!("Card {i}"), TextStyle::default()),
                1 => Node::rectangle(id, Rect::new(16., 90., 208., 54.)),
                _ => Node::ellipse(id, Rect::new(196., 14., 28., 28.)),
            };
            if part > 0 {
                n.fills = vec![Paint::solid(Color::rgb((i * 53 % 255) as u8, (i * 97 % 255) as u8, 160))];
            }
            doc.insert(card, n).unwrap();
        }
    }
    doc
}

fn ms(f: impl FnOnce()) -> f64 {
    let from = Instant::now();
    f();
    from.elapsed().as_secs_f64() * 1000.
}

fn best(times: usize, mut f: impl FnMut() -> f64) -> f64 {
    (0..times).map(|_| f()).fold(f64::INFINITY, f64::min)
}

/// A large glass over coloured squares on a 2x screen: a frame while it moves, and the time until it is sharp.
fn glass() -> (f64, f64) {
    let mut e = Editor::blank("glass");
    let page = e.page();
    for i in 0..300 {
        let r = Rect::new((i % 20) as f32 * 64., (i / 20) as f32 * 58., 56., 50.);
        let id = e.insert(Node::rectangle(NodeId(0), r), page, None).unwrap();
        let c = Color::rgb((i * 53 % 255) as u8, (i * 97 % 255) as u8, (i * 31 % 255) as u8);
        e.edit_nodes(&[id], |n| n.fills = vec![Paint::solid(c)]).unwrap();
    }
    let pane = e.insert(Node::rectangle(NodeId(0), Rect::new(20., 20., 1200., 800.)), page, None).unwrap();
    e.set_glass(&[pane], Some(&GlassEffect::default())).unwrap();
    let view = Viewport { offset: Vec2::ZERO, zoom: 1., dpr: 2. };
    let mut cache = TileCache::new();
    cache.drafts = true;
    let budget = || TileBudget::time(Duration::from_millis(9));
    cache.render_tiles(&e.doc, page, &view, SIZE, e.rev(), TileBudget::unlimited());
    let mut moves: Vec<f64> = (0..30)
        .map(|i| {
            e.edit_nodes(&[pane], |n| n.transform.tx = 20. + i as f32).unwrap();
            ms(|| drop(cache.render_tiles(&e.doc, page, &view, SIZE, e.rev(), budget())))
        })
        .collect();
    moves.sort_by(f64::total_cmp);
    let sharp = ms(|| {
        while cache.render_tiles(&e.doc, page, &view, SIZE, e.rev(), budget()).pending() > 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    (moves[moves.len() / 2], sharp)
}

fn measure() -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    let bytes = file::encode(&cards(20_000)).unwrap();
    out.insert("read ms".into(), best(5, || ms(|| drop(file::decode(&bytes).unwrap()))));
    let doc = file::decode(&bytes).unwrap();
    out.insert("write ms".into(), best(5, || ms(|| drop(file::encode(&doc).unwrap()))));
    let page = doc.pages[0];
    let held = USED.load(Relaxed);
    PEAK.store(held, Relaxed);
    let view = Viewport::default();
    let size = (1280, 880);
    out.insert("first view ms".into(), best(5, || ms(|| drop(TileCache::new().render_tiles(&doc, page, &view, size, 1, TileBudget::unlimited())))));
    let all = Viewport { zoom: 0.07, ..view };
    out.insert("whole page ms".into(), best(5, || ms(|| drop(TileCache::new().render_tiles(&doc, page, &all, size, 1, TileBudget::unlimited())))));
    out.insert("peak MB to draw".into(), (PEAK.load(Relaxed) - held) as f64 / 1e6);
    let runs: Vec<_> = (0..5).map(|_| glass()).collect();
    out.insert("glass move ms".into(), runs.iter().map(|r| r.0).fold(f64::INFINITY, f64::min));
    out.insert("glass sharp ms".into(), runs.iter().map(|r| r.1).fold(f64::INFINITY, f64::min));
    out
}

#[test]
#[ignore]
fn speed_and_memory_did_not_get_worse() {
    let path = std::env::var_os("VOUY_GATE").expect("VOUY_GATE names the file with the recorded numbers");
    let now = measure();
    for (what, value) in &now {
        println!("{what}: {value:.1}");
    }
    let Ok(text) = std::fs::read(&path) else {
        std::fs::write(&path, serde_json::to_vec_pretty(&now).unwrap()).unwrap();
        println!("recorded");
        return;
    };
    let before: BTreeMap<String, f64> = serde_json::from_slice(&text).unwrap();
    let worse: Vec<String> = now
        .iter()
        .filter_map(|(what, value)| {
            let old = *before.get(what)?;
            let slack = if what.ends_with(" ms") { NOISE_MS } else { 1.0 };
            (*value > old * 1.1 + slack).then(|| format!("{what}: {old:.1} before, {value:.1} now"))
        })
        .collect();
    assert!(worse.is_empty(), "{}", worse.join("; "));
}
