//! Timing of a glass layer. Run with
//! `cargo test -p vds-render --config 'profile.dev.package.vds-render.opt-level=3' --test glass_speed -- --ignored --nocapture`

mod common;
use common::*;
use std::time::Instant;
use vds_doc::*;
use vds_render::{render_page, tiny_skia::Pixmap, TileBudget, TileCache, Viewport};

fn scene(w: f32, h: f32, glass: bool) -> (T, NodeId) {
    let mut t = T::new();
    for i in 0..40 {
        let c = Color::rgb((i * 53 % 255) as u8, (i * 97 % 255) as u8, (i * 31 % 255) as u8);
        t.rect(None, Rect::new((i % 8) as f32 * 170.0, (i / 8) as f32 * 190.0, 120.0, 140.0), c);
    }
    let pane = t.rect(None, Rect::new(40.0, 40.0, w, h), Color { r: 1.0, g: 1.0, b: 1.0, a: 0.1 });
    t.node(pane).corner_radii = [40.0; 4];
    if glass {
        t.node(pane).effects = vec![Effect::Glass(GlassEffect {
            light_angle: 225.0,
            light_intensity: 0.7,
            refraction: 0.7,
            depth: 24.0,
            dispersion: 0.3,
            frost: 6.0,
            splay: 0.2,
            visible: true,
            ..Default::default()
        })];
    }
    (t, pane)
}

fn best(mut f: impl FnMut()) -> f64 {
    (0..7)
        .map(|_| {
            let s = Instant::now();
            f();
            s.elapsed().as_secs_f64() * 1000.0
        })
        .fold(f64::MAX, f64::min)
}

#[test]
#[ignore]
fn speed() {
    for (w, h) in [(400.0, 300.0), (1200.0, 800.0)] {
        for zoom in [1.0f32, 2.0] {
            let vp = Viewport { offset: Vec2::ZERO, zoom, dpr: 1.0 };
            let (pw, ph) = (((w + 80.0) * zoom) as u32, ((h + 80.0) * zoom) as u32);
            let page = |glass: bool| {
                let (t, _) = scene(w, h, glass);
                let mut pm = Pixmap::new(pw, ph).unwrap();
                best(|| render_page(&t.doc, t.page, &vp, &mut pm))
            };
            // Dragging the glass over the page, all visible tiles ready each time.
            let (mut t, pane) = scene(w, h, true);
            let mut cache = TileCache::new();
            cache.prefetch_ring = 0;
            let mut rev = 0;
            let mut drag = |t: &mut T, change: &mut dyn FnMut(&mut Node, u64)| {
                best(|| {
                    rev += 1;
                    change(t.node(pane), rev);
                    cache.render_tiles(&t.doc, t.page, &vp, (pw, ph), rev, TileBudget::unlimited());
                })
            };
            let moved = drag(&mut t, &mut |n, r| n.transform.tx = 40.0 + (r % 9) as f32);
            let resized = drag(&mut t, &mut |n, r| n.size.x = w - (r % 9) as f32);
            println!(
                "{w}x{h} at {zoom}x: page without glass {:.1} ms, with {:.1} ms, tiles after a move {moved:.1} ms, after a resize {resized:.1} ms",
                page(false),
                page(true)
            );
        }
    }
}
