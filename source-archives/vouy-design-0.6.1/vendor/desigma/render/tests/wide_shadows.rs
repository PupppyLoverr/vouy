//! Shadows with a large blur look like the slow ones and take no longer than others.

use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use vds_doc::*;
use vds_render::{render_page, set_fast_effects, TileBudget, TileCache, Viewport};

fn page_with(size: Vec2, radius: f32, inner: bool, kind: NodeKind, turn: bool) -> (Document, NodeId) {
    let mut d = Document::new("t");
    let page = d.add_page("p");
    let id = d.alloc_id();
    let mut n = Node::new(id, kind);
    n.transform = Affine::translate(150.0, 90.0);
    if turn {
        n.transform = n.transform * Affine { a: 0.8, b: 0.6, c: -0.6, d: 0.8, tx: 0.0, ty: 0.0 };
    }
    n.size = size;
    n.fills = vec![Paint::solid(Color::rgb(240, 240, 240))];
    let (color, offset) = (Color { r: 0.1, g: 0.2, b: 0.6, a: 0.9 }, Vec2::new(9.0, 14.0));
    n.effects = vec![if inner {
        Effect::InnerShadow { color, offset, radius, spread: 6.0, visible: true }
    } else {
        Effect::DropShadow { color, offset, radius, spread: 6.0, visible: true, show_behind: false }
    }];
    d.insert(page, n).unwrap();
    (d, page)
}

fn draw(d: &Document, page: NodeId, vp: Viewport, w: u32, h: u32) -> Pixmap {
    let mut pm = Pixmap::new(w, h).unwrap();
    render_page(d, page, &vp, &mut pm);
    pm
}

fn furthest(a: &[u8], b: &[u8]) -> u8 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap()
}

#[test]
fn a_large_blur_is_as_exact_as_a_small_one_and_as_fast() {
    let ellipse = NodeKind::Ellipse(Default::default());
    for (size, radius, inner, kind, turn) in [
        (Vec2::new(300.0, 200.0), 140.0, false, NodeKind::Rectangle, false),
        (Vec2::new(300.0, 200.0), 190.0, false, ellipse.clone(), false),
        (Vec2::new(260.0, 200.0), 150.0, true, NodeKind::Rectangle, true),
        (Vec2::new(300.0, 200.0), 260.0, true, ellipse, false),
    ] {
        let (d, page) = page_with(size, radius, inner, kind, turn);
        let vp = Viewport::default();
        let fast = draw(&d, page, vp, 640, 420);
        set_fast_effects(false);
        let slow = draw(&d, page, vp, 640, 420);
        set_fast_effects(true);
        // The edge of a curve depends a little on where it is drawn, so a few pixels may differ.
        let off = fast.data().iter().zip(slow.data()).filter(|(a, b)| a.abs_diff(**b) > 3).count();
        println!("{radius} inner {inner}: {off} values, {}", furthest(fast.data(), slow.data()));
        assert!(off < 40, "{radius} inner {inner}: {off}");
        let mut cache = TileCache::new();
        let tiles = cache.render_tiles(&d, page, &vp, (640, 420), 1, TileBudget::unlimited());
        for t in tiles.tiles {
            let (ox, oy) = t.key.device_origin();
            for y in 0..256.min(420 - oy) as usize {
                let row = |pm: &Pixmap, x: i32, y: usize| {
                    let from = (y * pm.width() as usize + x as usize) * 4;
                    pm.data()[from..from + 4 * 256.min(640 - ox) as usize].to_vec()
                };
                assert!(furthest(&row(&t.pixmap, 0, y), &row(&fast, ox, y + oy as usize)) <= 2);
            }
        }
    }
    for (radius, zoom) in [(300.0, 1.0), (1000.0, 1.0), (1000.0, 2.0), (1000.0, 256.0), (1.0e30, 1.0)] {
        for inner in [false, true] {
            let (d, page) = page_with(Vec2::new(300.0, 200.0), radius, inner, NodeKind::Rectangle, false);
            let from = Instant::now();
            draw(&d, page, Viewport { zoom, ..Default::default() }, 1280, 800);
            assert!(from.elapsed() < Duration::from_millis(1500), "{radius} at {zoom}: {:?}", from.elapsed());
        }
    }
}
