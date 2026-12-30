//! A layer draws a limited number of effects, so that a hostile file cannot stop the window.

use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use vds_doc::*;
use vds_render::{render_page, Viewport};

#[test]
fn a_layer_with_thousands_of_shadows_draws_the_first_ones() {
    let mut d = Document::new("t");
    let page = d.add_page("p");
    let id = d.alloc_id();
    let mut n = Node::new(id, NodeKind::Rectangle);
    n.transform = Affine::translate(150.0, 90.0);
    n.size = Vec2::new(200.0, 200.0);
    n.fills = vec![Paint::solid(Color::rgb(240, 240, 240))];
    d.insert(page, n).unwrap();
    let color = Color { r: 0.1, g: 0.2, b: 0.6, a: 0.1 };
    let one = Effect::DropShadow { color, offset: Vec2::new(4.0, 4.0), radius: 200.0, spread: 1.0, visible: true, show_behind: false };
    let mut hidden = one.clone();
    let Effect::DropShadow { visible, .. } = &mut hidden else { unreachable!() };
    *visible = false;
    let full = |n: usize| std::iter::once(hidden.clone()).chain(std::iter::repeat_n(one.clone(), n)).collect::<Vec<_>>();
    let draw = |d: &Document| {
        let mut pm = Pixmap::new(640, 420).unwrap();
        render_page(d, page, &Viewport::default(), &mut pm);
        pm
    };
    d.get_mut(id).unwrap().effects = full(MAX_EFFECTS - 1);
    let fewer = draw(&d);
    d.get_mut(id).unwrap().effects = full(MAX_EFFECTS);
    let few = draw(&d);
    d.get_mut(id).unwrap().effects = full(3000);
    let from = Instant::now();
    let many = draw(&d);
    assert!(from.elapsed() < Duration::from_secs(8), "{:?}", from.elapsed());
    assert!(few.data() == many.data());
    assert!(few.data() != fewer.data());
}
