//! Optics of the glass effect, tiles against full renders, blurs that change over a layer.

mod common;

use common::*;
use vds_doc::*;
use vds_render::tiny_skia::Pixmap;
use vds_render::{render_backdrop, render_node, render_page, TileBudget, TileCache, Viewport, TILE_SIZE};

fn lens() -> GlassEffect {
    GlassEffect {
        light_angle: 225.0,
        light_intensity: 0.0,
        refraction: 1.0,
        depth: 30.0,
        dispersion: 0.0,
        frost: 0.0,
        splay: 0.0,
        visible: true,
        ..Default::default()
    }
}

fn give(t: &mut T, id: NodeId, g: GlassEffect) {
    t.node(id).fills.clear();
    t.node(id).effects = vec![Effect::Glass(g)];
}

/// Stripes across, 10 wide, every 20.
fn stripes(t: &mut T, size: f32) {
    for i in 0..(size / 20.0) as i32 {
        t.rect(None, Rect::new(i as f32 * 20.0, 0.0, 10.0, size), Color::rgb(20, 60, 200));
    }
}

fn delta(a: [u8; 4], b: [u8; 4]) -> i32 {
    a.iter().zip(b).map(|(x, y)| (*x as i32 - y as i32).abs()).max().unwrap()
}

#[test]
fn the_middle_is_not_bent_and_the_outside_not_touched() {
    let mut t = T::new();
    stripes(&mut t, 300.0);
    let before = t.render(300, 300);
    let g = t.rect(None, Rect::new(50.0, 50.0, 200.0, 200.0), RED);
    give(&mut t, g, lens());
    let after = t.render(300, 300);
    for y in 0..300 {
        for x in 0..300 {
            let inside = (90..210).contains(&x) && (90..210).contains(&y);
            let outside = !(49..251).contains(&x) || !(49..251).contains(&y);
            if inside || outside {
                assert!(delta(px(&before, x, y), px(&after, x, y)) <= 1, "{x} {y}");
            }
        }
    }
    let changed = (52..80).filter(|x| delta(px(&before, *x, 150), px(&after, *x, 150)) > 40).count();
    assert!(changed > 5, "{changed}");
}

/// Red on the left, blue on the right behind the glass: near the left rim the lens shows what
/// lies further in, so a colour edge just inside of it moves towards the rim, and only once.
#[test]
fn the_rim_shows_what_lies_further_in() {
    let mut t = T::new();
    t.rect(None, Rect::new(0.0, 0.0, 62.0, 300.0), RED);
    t.rect(None, Rect::new(62.0, 0.0, 238.0, 300.0), BLUE);
    let g = t.rect(None, Rect::new(50.0, 50.0, 200.0, 200.0), RED);
    give(&mut t, g, lens());
    let pm = t.render(300, 300);
    // Without the lens everything left of 62 is red.
    let blue = (51..74).all(|x| px(&pm, x, 150)[2] > 200);
    assert!(blue && px(&pm, 45, 150)[0] > 200, "{:?}", (48..74).map(|x| px(&pm, x, 150)).collect::<Vec<_>>());
}

#[test]
fn a_symmetric_shape_gives_a_symmetric_picture() {
    let mut t = T::new();
    t.rect(None, Rect::new(0.0, 0.0, 200.0, 200.0), Color::rgb(240, 200, 60));
    for r in [70.0, 45.0, 20.0] {
        let c = if r == 45.0 { Color::rgb(250, 250, 250) } else { Color::rgb(30, 90, 160) };
        let e = t.add(None, |id| Node::ellipse(id, Rect::new(100.0 - r, 100.0 - r, 2.0 * r, 2.0 * r)));
        t.node(e).fills = vec![Paint::solid(c)];
    }
    let shapes: [fn(NodeId) -> Node; 2] = [
        |id| Node::ellipse(id, Rect::new(40.0, 40.0, 120.0, 120.0)),
        |id| {
            let mut n = Node::rectangle(id, Rect::new(40.0, 40.0, 120.0, 120.0));
            n.corner_radii = [30.0; 4];
            n
        },
    ];
    for shape in shapes {
        let mut t = T { doc: t.doc.clone(), page: t.page };
        let g = t.add(None, shape);
        give(&mut t, g, GlassEffect { dispersion: 0.5, frost: 4.0, ..lens() });
        let pm = t.render(200, 200);
        let mut worst = 0;
        for y in 0..200 {
            for x in 0..200 {
                let p = px(&pm, x, y);
                worst = worst.max(delta(p, px(&pm, 199 - x, y))).max(delta(p, px(&pm, x, 199 - y))).max(delta(p, px(&pm, y, x)));
            }
        }
        assert!(worst <= 24, "{worst}");
    }
}

#[test]
fn light_is_on_the_page_and_does_not_turn_with_the_layer() {
    let bright = |turn: f32| {
        let mut t = T::new();
        t.rect(None, Rect::new(0.0, 0.0, 200.0, 200.0), Color::rgb(40, 40, 40));
        let g = t.add(None, |id| Node::ellipse(id, Rect::new(0.0, 0.0, 120.0, 120.0)));
        give(&mut t, g, GlassEffect { light_angle: 180.0, light_intensity: 1.0, ..lens() });
        t.node(g).transform = Affine::translate(100.0, 100.0) * Affine::rotate(turn) * Affine::translate(-60.0, -60.0);
        let pm = t.render(200, 200);
        let side = |xs: std::ops::Range<u32>| xs.map(|x| px(&pm, x, 100)[0] as i32).max().unwrap();
        (side(40..46), side(154..160), px(&pm, 100, 100)[0] as i32)
    };
    for turn in [0.0, 0.7, 2.5] {
        let (left, right, middle) = bright(turn);
        assert!(left > right + 20 && right > middle + 20, "{turn}: {left} {right} {middle}");
    }
}

#[test]
fn splay_carries_the_light_into_the_surface() {
    let sum = |splay: f32| {
        let mut t = T::new();
        t.rect(None, Rect::new(0.0, 0.0, 200.0, 200.0), Color::rgb(40, 40, 40));
        let g = t.rect(None, Rect::new(40.0, 40.0, 120.0, 120.0), RED);
        give(&mut t, g, GlassEffect { light_intensity: 1.0, splay, ..lens() });
        let pm = t.render(200, 200);
        (52..75).map(|x| px(&pm, x, 100)[0] as i32).sum::<i32>()
    };
    assert!(sum(1.0) > sum(0.0) + 60, "{} {}", sum(1.0), sum(0.0));
}

#[test]
fn hostile_values_neither_panic_nor_hang() {
    let odd = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0, 1e-30, 1e9, f32::MAX];
    for v in odd {
        for field in 0..7 {
            let mut t = T::new();
            stripes(&mut t, 120.0);
            let g = t.rect(None, Rect::new(20.0, 20.0, 80.0, 60.0), RED);
            let mut e = GlassEffect { light_intensity: 0.5, dispersion: 0.3, frost: 3.0, ..lens() };
            *[&mut e.light_angle, &mut e.light_intensity, &mut e.refraction, &mut e.depth, &mut e.dispersion, &mut e.frost, &mut e.splay][field] = v;
            give(&mut t, g, e);
            t.render(120, 120);
        }
        let mut t = T::new();
        stripes(&mut t, 120.0);
        let g = t.rect(None, Rect::new(20.0, 20.0, 80.0, 60.0), RED);
        let p = ProgressiveBlur { start: Vec2::new(v, 0.0), end: Vec2::new(0.0, v), start_radius: v };
        t.node(g).effects = vec![
            Effect::BackgroundBlur { radius: v, visible: true, progressive: Some(p) },
            Effect::LayerBlur { radius: v, visible: true, progressive: Some(p) },
        ];
        t.render(120, 120);
        let size = if v.is_finite() { v.abs() } else { 10.0 };
        t.node(g).size = Vec2::new(size, 40.0);
        give(&mut t, g, lens());
        t.render(120, 120);
        t.node(g).size = Vec2::new(80.0, 60.0);
        for a in [Affine { a: v, ..Affine::IDENTITY }, Affine { tx: v, ..Affine::IDENTITY }, Affine { a: 0.0, b: 0.0, c: 0.0, d: 0.0, tx: 0.0, ty: 0.0 }] {
            t.node(g).transform = a;
            t.render(120, 120);
        }
    }
}

const SIDE: u32 = 3 * TILE_SIZE;

/// Glass over glass, turned glass, glass in a translucent group and in a clipping frame.
fn stacked() -> T {
    let mut t = T::new();
    stripes(&mut t, 760.0);
    for i in 0..12 {
        t.rect(None, Rect::new(0.0, i as f32 * 64.0, 760.0, 9.0), Color::rgb(230, 80, 40));
    }
    let look = |depth, frost| GlassEffect { light_intensity: 0.8, dispersion: 0.4, splay: 0.3, depth, frost, ..lens() };
    let a = t.rect(None, Rect::new(180.0, 150.0, 360.0, 300.0), RED);
    give(&mut t, a, look(40.0, 6.0));
    let b = t.rect(None, Rect::new(300.0, 230.0, 300.0, 330.0), RED);
    give(&mut t, b, look(60.0, 3.0));
    t.node(b).corner_radii = [80.0; 4];
    let group = t.add(None, |id| {
        let mut n = Node::frame(id, Rect::new(60.0, 480.0, 500.0, 220.0));
        n.kind.frame_props_mut().unwrap().clips_content = true;
        n.fills = vec![Paint::solid(Color::rgb(60, 200, 120).with_alpha(0.3))];
        n.opacity = 0.7;
        n
    });
    let c = t.add(Some(group), |id| Node::ellipse(id, Rect::new(120.0, 40.0, 260.0, 260.0)));
    give(&mut t, c, look(50.0, 8.0));
    let d = t.rect(None, Rect::new(0.0, 0.0, 200.0, 90.0), RED);
    give(&mut t, d, look(30.0, 0.0));
    t.node(d).transform = Affine { a: 0.75, b: 0.5, c: -0.5, d: 0.75, tx: 90.0, ty: 180.0 };
    t
}

fn full(t: &T, zoom: f32, at: (i32, i32)) -> Pixmap {
    // The margin is a whole number of tiles, so that nothing moves by a part of a pixel.
    const M: u32 = TILE_SIZE;
    let offset = Vec2::new((at.0 - M as i32) as f32 / zoom, (at.1 - M as i32) as f32 / zoom);
    let mut big = Pixmap::new(SIDE + 2 * M, SIDE + 2 * M).unwrap();
    render_page(&t.doc, t.page, &Viewport { offset, zoom, dpr: 1.0 }, &mut big);
    let mut out = Pixmap::new(SIDE, SIDE).unwrap();
    out.draw_pixmap(-(M as i32), -(M as i32), big.as_ref(), &Default::default(), Default::default(), None);
    out
}

fn tiled(t: &T, cache: &mut TileCache, zoom: f32, at: (i32, i32), revision: u64) -> Pixmap {
    let vp = Viewport { offset: Vec2::new(at.0 as f32 / zoom, at.1 as f32 / zoom), zoom, dpr: 1.0 };
    let f = cache.render_tiles(&t.doc, t.page, &vp, (SIDE, SIDE), revision, TileBudget::unlimited());
    let mut out = Pixmap::new(SIDE, SIDE).unwrap();
    for tile in &f.tiles {
        let (x, y) = tile.key.device_origin();
        out.draw_pixmap(x - at.0, y - at.1, tile.pixmap.as_ref().as_ref(), &Default::default(), Default::default(), None);
    }
    out
}

/// (pixels that differ by more than `tol`, largest difference)
fn differ(a: &Pixmap, b: &Pixmap, tol: i32) -> (usize, i32) {
    let each = a.data().chunks(4).zip(b.data().chunks(4)).map(|(p, q)| p.iter().zip(q).map(|(x, y)| (*x as i32 - *y as i32).abs()).max().unwrap());
    each.fold((0, 0), |(n, m), d| (n + (d > tol) as usize, m.max(d)))
}

#[test]
fn tiles_of_stacked_glass_have_no_seams() {
    let t = stacked();
    let t256 = TILE_SIZE as i32;
    for (zoom, at) in [(0.1, (0, 0)), (0.5, (0, 0)), (1.0, (0, 0)), (2.0, (t256, t256)), (4.0, (4 * t256, 4 * t256)), (16.0, (19 * t256, 15 * t256))] {
        let (a, b) = (tiled(&t, &mut TileCache::new(), zoom, at, 1), full(&t, zoom, at));
        let (n, max) = differ(&a, &b, 8);
        // Single pixels on curved outlines may differ, as they do for plain shapes in tiles.
        assert!(n <= 200 && max <= 48, "zoom {zoom}: {n} pixels differ, by up to {max}");
        // A seam is a straight line of them.
        let off = |x: u32, y: u32| delta(px(&a, x, y), px(&b, x, y)) > 8;
        for i in 0..SIDE {
            let line = (0..SIDE).filter(|k| off(i, *k)).count().max((0..SIDE).filter(|k| off(*k, i)).count());
            assert!(line <= 12, "zoom {zoom}: {line} pixels differ along line {i}");
        }
    }
}

#[test]
fn a_change_behind_glass_draws_the_glass_again() {
    let mut t = stacked();
    let dot = t.add(None, |id| Node::ellipse(id, Rect::new(290.0, 240.0, 30.0, 30.0)));
    t.node(dot).fills = vec![Paint::solid(Color::BLACK)];
    t.doc.reparent(dot, t.page, 0).unwrap();
    let mut cache = TileCache::new();
    for (i, (x, y)) in [(290.0, 240.0), (330.0, 260.0), (560.0, 540.0), (170.0, 660.0), (100.0, 200.0)].into_iter().enumerate() {
        t.node(dot).transform = Affine::translate(x, y);
        let (n, max) = differ(&tiled(&t, &mut cache, 1.0, (0, 0), i as u64 + 1), &full(&t, 1.0, (0, 0)), 8);
        assert!(n <= 60, "{x} {y}: {n} pixels differ, by up to {max}");
    }
}

#[test]
fn glass_looks_alike_at_every_zoom() {
    let mut t = T::new();
    t.rect(None, Rect::new(0.0, 0.0, 400.0, 170.0), RED);
    t.rect(None, Rect::new(0.0, 170.0, 400.0, 230.0), BLUE);
    let g = t.rect(None, Rect::new(100.0, 100.0, 200.0, 200.0), RED);
    give(&mut t, g, GlassEffect { depth: 60.0, frost: 4.0, light_intensity: 0.6, ..lens() });
    let at = |zoom: f32, x: f32, y: f32| {
        let mut pm = Pixmap::new(41, 41).unwrap();
        render_page(&t.doc, t.page, &Viewport { offset: Vec2::new(x - 20.5 / zoom, y - 20.5 / zoom), zoom, dpr: 1.0 }, &mut pm);
        px(&pm, 20, 20)
    };
    for (x, y) in [(200.0, 200.0), (200.0, 115.0), (110.0, 140.0), (285.0, 230.0), (200.0, 280.0)] {
        let one = at(1.0, x, y);
        for zoom in [2.0, 6.0, 16.0] {
            let p = at(zoom, x, y);
            assert!(delta(one, p) <= 40, "{x} {y} at {zoom}: {p:?}, at 1: {one:?}");
        }
    }
}

#[test]
fn sizes_from_tiny_to_large_and_flat_layers_draw() {
    for side in [0.0, 0.5, 2.0, 24.0, 1200.0] {
        for depth in [0.0, 12.0, 400.0] {
            let mut t = T::new();
            stripes(&mut t, 200.0);
            let g = t.rect(None, Rect::new(10.0, 10.0, side, side), RED);
            give(&mut t, g, GlassEffect { depth, light_intensity: 0.8, ..lens() });
            let pm = t.render(200, 200);
            assert_eq!(px(&pm, 5, 5)[3], 255);
        }
    }
}

#[test]
fn a_progressive_blur_grows_along_its_line() {
    let blurred = |own: bool, p: Option<ProgressiveBlur>| {
        let mut t = T::new();
        if own {
            let f = t.add(None, |id| Node::frame(id, Rect::new(0.0, 0.0, 200.0, 200.0)));
            for i in 0..10 {
                t.rect(Some(f), Rect::new(i as f32 * 20.0, 0.0, 10.0, 200.0), Color::BLACK);
            }
            t.node(f).effects = vec![Effect::LayerBlur { radius: 24.0, visible: true, progressive: p }];
        } else {
            stripes(&mut t, 200.0);
            let r = t.rect(None, Rect::new(0.0, 0.0, 200.0, 200.0), RED);
            t.node(r).fills.clear();
            t.node(r).effects = vec![Effect::BackgroundBlur { radius: 24.0, visible: true, progressive: p }];
        }
        let pm = t.render(200, 200);
        // Contrast of the stripes in a row.
        [20, 100, 180].map(|y| {
            let row = (60..140).map(|x| px(&pm, x, y)[0] as i32);
            row.clone().max().unwrap() - row.min().unwrap()
        })
    };
    for own in [true, false] {
        let [a, b, c] = blurred(own, Some(ProgressiveBlur::DOWN));
        assert!(a > b + 20 && b > c, "{own}: {a} {b} {c}");
        assert!(c < 30, "{own}: {c}");
        let [a, _, c] = blurred(own, Some(ProgressiveBlur { start: Vec2::new(0.5, 1.0), end: Vec2::new(0.5, 0.0), start_radius: 0.0 }));
        assert!(c > a + 20, "{own}: {a} {c}");
        let same = ProgressiveBlur { start_radius: 24.0, ..ProgressiveBlur::DOWN };
        let (even, plain) = (blurred(own, Some(same)), blurred(own, None));
        assert!(even.iter().zip(plain).all(|(a, b)| (a - b).abs() <= 6), "{own}: {even:?} {plain:?}");
    }
}

#[test]
fn tiles_of_progressive_blurs_have_no_seams() {
    let mut t = T::new();
    stripes(&mut t, 760.0);
    let r = t.rect(None, Rect::new(100.0, 130.0, 500.0, 420.0), RED);
    t.node(r).fills.clear();
    t.node(r).effects = vec![Effect::BackgroundBlur { radius: 40.0, visible: true, progressive: Some(ProgressiveBlur::DOWN) }];
    let o = t.rect(None, Rect::new(230.0, 200.0, 200.0, 420.0), RED);
    t.node(o).effects = vec![Effect::LayerBlur { radius: 30.0, visible: true, progressive: Some(ProgressiveBlur::DOWN) }];
    for zoom in [0.5, 1.0, 2.0] {
        let (n, max) = differ(&tiled(&t, &mut TileCache::new(), zoom, (0, 0), 1), &full(&t, zoom, (0, 0)), 4);
        assert!(n == 0, "zoom {zoom}: {n} pixels differ, by up to {max}");
    }
}

#[test]
fn the_backdrop_picture_holds_only_the_glass() {
    let mut t = T::new();
    let f = t.add(None, |id| Node::frame(id, Rect::new(50.0, 60.0, 200.0, 200.0)));
    t.node(f).fills = vec![Paint::solid(BLUE)];
    let g = t.rect(Some(f), Rect::new(40.0, 40.0, 100.0, 80.0), RED);
    t.node(g).effects = vec![Effect::Glass(lens())];
    let over = t.rect(Some(f), Rect::new(0.0, 0.0, 200.0, 200.0), Color::BLACK);
    let p = render_backdrop(&t.doc, f, g, 2.0, 0).unwrap();
    assert!(p.has_backdrop);
    assert_eq!(p.origin, (80, 80));
    assert_eq!((p.pixmap.width(), p.pixmap.height()), (200, 160));
    // Neither the red fill of the glass nor the black layer above it.
    assert!(near(px(&p.pixmap, 100, 80), [0, 0, 255, 255], 2), "{:?}", px(&p.pixmap, 100, 80));
    assert!(!render_backdrop(&t.doc, g, g, 1.0, 0).unwrap().has_backdrop);
    assert!(render_backdrop(&t.doc, g, over, 1.0, 0).is_none());
    assert!(render_backdrop(&t.doc, f, g, f32::NAN, 0).is_none());
    assert!(render_node(&t.doc, f, 1.0).is_some());
}
