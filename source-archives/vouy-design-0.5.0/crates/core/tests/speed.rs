//! How long a frame takes while something is dragged over a photo. Run with
//! `cargo test --release -p vouy-design-core --test speed -- --ignored --nocapture`

use std::time::{Duration, Instant};

use vouy_design_core::Editor;
use vouy_design_core::doc::{Color, GlassEffect, Node, NodeId, Paint, Rect, TextStyle, Vec2};
use vouy_design_core::play::Player;
use vouy_design_core::render::{TileBudget, TileCache, Viewport};

fn photo() -> Vec<u8> {
    let mut e = Editor::blank("photo");
    let page = e.page();
    let sheet = e.insert(Node::frame(NodeId(0), Rect::new(0., 0., 1600., 1000.)), page, None).unwrap();
    for i in 0..400 {
        let r = Rect::new((i % 25) as f32 * 64., (i / 25) as f32 * 64., 60., 60.);
        let id = e.insert(Node::rectangle(NodeId(0), r), sheet, None).unwrap();
        let c = Color::rgb((i * 53 % 255) as u8, (i * 97 % 255) as u8, (i * 31 % 255) as u8);
        e.edit_nodes(&[id], |n| n.fills = vec![Paint::solid(c)]).unwrap();
    }
    Player::new(&e.doc, sheet).unwrap().render(1.).unwrap().encode_png().unwrap()
}

fn spread(mut times: Vec<f64>) -> String {
    times.sort_by(f64::total_cmp);
    format!("middle {:5.1} ms, worst {:5.1} ms", times[times.len() / 2], times[times.len() - 1])
}

#[test]
#[ignore]
fn dragging_over_a_photo() {
    let photo = photo();
    for (what, w, h, glass) in [("glass", 400., 300., true), ("glass", 1200., 800., true), ("layer", 400., 300., false)] {
        for dpr in [1., 2.] {
            let mut e = Editor::blank("t");
            let page = e.page();
            let back = e.insert(Node::rectangle(NodeId(0), Rect::new(0., 0., 1280., 880.)), page, None).unwrap();
            e.set_image_fill(&[back], photo.clone()).unwrap();
            let pane = e.insert(Node::rectangle(NodeId(0), Rect::new(20., 20., w, h)), page, None).unwrap();
            e.edit_nodes(&[pane], |n| (n.corner_radii, n.fills[0].opacity) = ([32.; 4], 0.2)).unwrap();
            if glass {
                e.set_glass(&[pane], Some(&GlassEffect::default())).unwrap();
            }
            let view = Viewport { offset: Vec2::ZERO, zoom: 1., dpr };
            let size = ((1280. * dpr) as u32, (880. * dpr) as u32);
            let mut cache = TileCache::new();
            cache.drafts = true;
            cache.render_tiles(&e.doc, page, &view, size, e.rev(), TileBudget::unlimited());
            let mut frames = Vec::new();
            for i in 0..40 {
                e.edit_nodes(&[pane], |n| n.transform.tx = 20. + i as f32).unwrap();
                let one = Instant::now();
                cache.render_tiles(&e.doc, page, &view, size, e.rev(), TileBudget::time(Duration::from_millis(9)));
                frames.push(one.elapsed().as_secs_f64() * 1000.);
            }
            let from = Instant::now();
            while cache.render_tiles(&e.doc, page, &view, size, e.rev(), TileBudget::time(Duration::from_millis(9))).pending() > 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
            let sharp = from.elapsed().as_secs_f64() * 1000.;
            println!("{what} {w}x{h} at {dpr}x: a move {}. In full {sharp:.0} ms after the last one", spread(frames));
        }
    }
}

/// Rows of cards with a title, a line of text and a badge, as a big file has them.
fn many_layers(count: usize) -> vouy_design_core::doc::Document {
    let mut doc = vouy_design_core::doc::Document::new("many");
    let page = doc.add_page("Page 1");
    let wide = ((count / 5) as f32).sqrt().ceil() as usize;
    for i in 0..count / 5 {
        let at = Rect::new((i % wide) as f32 * 260., (i / wide) as f32 * 180., 240., 160.);
        let card = doc.alloc_id();
        doc.insert(page, Node::frame(card, at)).unwrap();
        let tint = Color::rgb((i * 53 % 255) as u8, (i * 97 % 255) as u8, (i * 31 % 255) as u8);
        for part in 0..4 {
            let id = doc.alloc_id();
            let mut n = match part {
                0 => Node::text(id, Rect::new(16., 16., 150., 20.), format!("Card {i}"), TextStyle::default()),
                1 => Node::text(id, Rect::new(16., 44., 200., 20.), "A line of text", TextStyle::default()),
                2 => Node::rectangle(id, Rect::new(16., 90., 208., 54.)),
                _ => Node::ellipse(id, Rect::new(196., 14., 28., 28.)),
            };
            if part > 1 {
                n.fills = vec![Paint::solid(tint)];
            }
            doc.insert(card, n).unwrap();
        }
    }
    doc
}

fn time<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let from = Instant::now();
    let out = f();
    println!("  {what}: {:.1} ms", from.elapsed().as_secs_f64() * 1000.);
    out
}

fn repeat(what: &str, times: usize, mut f: impl FnMut(usize)) {
    let took = (0..times)
        .map(|i| {
            let from = Instant::now();
            f(i);
            from.elapsed().as_secs_f64() * 1000.
        })
        .collect();
    println!("  {what}: {}", spread(took));
}

fn work_through(e: &mut Editor) {
    use vouy_design_core::canvas::HitIndex;
    let page = e.page();
    let size = (1280, 880);
    let budget = || TileBudget::time(Duration::from_millis(9));
    let start = e.page_bounds().unwrap();
    let view = |x: f32, y: f32, zoom: f32| Viewport { offset: Vec2::new(start.x + x, start.y + y), zoom, dpr: 1. };
    let mut cache = TileCache::new();
    cache.drafts = true;
    time("first tiles in view", || cache.render_tiles(&e.doc, page, &view(0., 0., 1.), size, e.rev(), TileBudget::unlimited()));
    repeat("pan", 60, |i| {
        cache.render_tiles(&e.doc, page, &view(i as f32 * 24., i as f32 * 12., 1.), size, e.rev(), budget());
    });
    repeat("zoom", 30, |i| {
        cache.render_tiles(&e.doc, page, &view(0., 0., 1. - i as f32 * 0.03), size, e.rev(), budget());
    });
    let all = (size.0 as f32 / start.w).min(size.1 as f32 / start.h);
    time("whole page in view", || cache.render_tiles(&e.doc, page, &view(0., 0., all), size, e.rev(), TileBudget::unlimited()));
    cache.render_tiles(&e.doc, page, &view(0., 0., 1.), size, e.rev(), TileBudget::unlimited());

    let hits = time("index for clicks", || HitIndex::build(e));
    repeat("find the layer under the pointer", 40, |i| {
        hits.hit(e, Vec2::new(start.x + i as f32 * 31., start.y + 60.), 2., true);
    });
    let id = hits.hit(e, Vec2::new(start.x + 40., start.y + 110.), 2., true).unwrap_or(e.page_node().children[0]);
    repeat("select", 20, |_| e.select([id]));
    repeat("a frame of a drag, document", 20, |i| e.preview(|doc, ed| ed.node(doc, id).unwrap().transform.tx += i as f32));
    repeat("a frame of a drag, all", 20, |i| {
        e.preview(|doc, ed| ed.node(doc, id).unwrap().transform.tx += i as f32);
        // The canvas tells the tiles the same way what changed.
        if let Some((from, ids)) = cache.rev().and_then(|from| Some((from, e.touched_since(from)?))) {
            cache.hint(from, ids.clone());
        }
        cache.render_tiles(&e.doc, page, &view(0., 0., 1.), size, e.rev(), budget());
    });
    repeat("end of a drag", 1, |_| assert!(e.commit_live()));
    repeat("change a value", 20, |i| {
        e.edit_nodes(&[id], |n| n.opacity = 0.5 + i as f32 / 100.).unwrap();
    });
    repeat("undo", 10, |_| assert!(e.undo().unwrap()));
    repeat("redo", 10, |_| assert!(e.redo().unwrap()));
}

/// The work of the window without the window, in files with many layers.
#[test]
#[ignore]
fn big_files() {
    for count in [10_000, 50_000] {
        println!("{count} layers");
        let bytes = vouy_design_core::file::encode(&many_layers(count)).unwrap();
        println!("  file: {:.1} MB", bytes.len() as f64 / 1e6);
        let doc = time("read", || vouy_design_core::file::decode(&bytes).unwrap());
        let mut e = time("open", || Editor::open(doc));
        work_through(&mut e);
        time("write", || vouy_design_core::file::encode(&e.doc).unwrap());
    }
}

/// The same for a file of your own, named in VOUY_DESIGN_FILE.
#[test]
#[ignore]
fn own_file() {
    let Some(path) = std::env::var_os("VOUY_DESIGN_FILE") else { return };
    let doc = time("read", || vouy_design_core::file::load(std::path::Path::new(&path)).unwrap().doc);
    println!("  {} layers", doc.nodes.len());
    let mut e = time("open", || Editor::open(doc));
    work_through(&mut e);
}
