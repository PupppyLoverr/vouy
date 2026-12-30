//! Timing of a drag in a large design. Run with
//! `cargo test -p vouy-design-core --config 'profile.dev.opt-level=3' --config 'profile.dev.package."*".opt-level=3' --test many_layers -- --ignored --nocapture`

use std::time::Instant;

use vouy_design_core::Editor;
use vouy_design_core::canvas::{Drag, DragKind, HitIndex, Mods};
use vouy_design_core::doc::{Node, NodeId, Rect, Vec2};
use vouy_design_core::render::{TileBudget, TileCache, Viewport};

#[test]
#[ignore]
fn one_layer_moves_among_thousands() {
    let mut e = Editor::blank("t");
    let page = e.page();
    let mut ids = Vec::new();
    for i in 0..5000u32 {
        let r = Rect::new((i % 100) as f32 * 14., (i / 100) as f32 * 18., 12., 14.);
        let n = if i % 5 == 0 { Node::text(NodeId(0), r, "Label", Default::default()) } else { Node::rectangle(NodeId(0), r) };
        ids.push(e.insert(n, page, None).unwrap());
    }
    e.select([ids[2151]]);
    let view = Rect::new(0., 0., 1200., 800.);
    let from = Instant::now();
    let mut drag = Drag::begin(&e, &[ids[2151]], DragKind::Move, Vec2::new(720., 380.), Some(view)).unwrap();
    println!("begin {:?}", from.elapsed());
    let mut tiles = TileCache::new();
    tiles.render_tiles(&e.doc, page, &Viewport::default(), (1200, 800), e.rev(), TileBudget::unlimited());
    let mods = Mods { snap: true, ..Default::default() };
    let mut spent = [0.; 4];
    for i in 1..=50 {
        let mut part = |at: usize, from: Instant| spent[at] += from.elapsed().as_secs_f64() * 1000. / 50.;
        let from = Instant::now();
        drag.update(&mut e, Vec2::new(720. + i as f32 * 3., 380.), mods, 6.);
        part(0, from);
        let from = Instant::now();
        HitIndex::build(&e);
        part(1, from);
        let from = Instant::now();
        tiles.render_tiles(&e.doc, page, &Viewport::default(), (1200, 800), e.rev(), TileBudget::time(std::time::Duration::from_millis(9)));
        part(2, from);
        let from = Instant::now();
        e.top_selection();
        e.editable_selection();
        part(3, from);
    }
    println!("ms a frame: move {:.2}, hit index {:.2}, tiles {:.2}, selection {:.2}", spent[0], spent[1], spent[2], spent[3]);
    let from = Instant::now();
    drag.finish(&mut e).unwrap();
    println!("finish {:?}", from.elapsed());
}
