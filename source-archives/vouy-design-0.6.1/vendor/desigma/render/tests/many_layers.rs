//! Timing of one moved layer among thousands. Run with
//! `cargo test -p vds-render --config 'profile.dev.package.vds-render.opt-level=3' --config 'profile.dev.package.vds-doc.opt-level=3' --test many_layers -- --ignored --nocapture`

mod common;
use common::*;
use std::time::{Duration, Instant};
use vds_doc::*;
use vds_render::{TileBudget, TileCache, Viewport};

#[test]
#[ignore]
fn one_moved_layer_among_thousands() {
    let mut t = T::new();
    let mut ids = Vec::new();
    for i in 0..5000 {
        let (x, y) = ((i % 100) as f32 * 14.0, (i / 100) as f32 * 18.0);
        if i % 5 == 0 {
            ids.push(t.add(None, |id| Node::text(id, Rect::new(x, y, 12.0, 14.0), "Label", TextStyle { font_size: 6.0, ..Default::default() })));
        } else {
            ids.push(t.rect(None, Rect::new(x, y, 12.0, 14.0), Color::rgb((i * 53 % 255) as u8, (i * 97 % 255) as u8, 90)));
        }
    }
    for budget in [Duration::from_millis(9), Duration::ZERO] {
        let mut cache = TileCache::new();
        cache.drafts = true;
        let vp = Viewport::default();
        let mut times = Vec::new();
        cache.render_tiles(&t.doc, t.page, &vp, (1200, 800), 1, TileBudget::unlimited());
        for rev in 2..32 {
            t.node(ids[2151]).transform.tx += 3.0;
            let from = Instant::now();
            let frame = cache.render_tiles(&t.doc, t.page, &vp, (1200, 800), rev, TileBudget::time(budget));
            times.push((from.elapsed().as_secs_f64() * 1000.0, frame.rendered, frame.pending()));
        }
        println!("budget {budget:?}: {times:.1?}");
    }
}
