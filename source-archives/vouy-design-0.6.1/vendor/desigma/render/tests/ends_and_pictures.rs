//! End marks of lines and the placement and colours of picture paints.

use std::sync::Arc;
use tiny_skia::Pixmap;
use vds_doc::{
    Affine, Color, Document, FillRule, ImageAdjust, ImageProps, ImageScaleMode, Node, NodeId, NodeKind, Paint, PaintKind, Path, PathCmd, Rect, Stroke, StrokeAlign, StrokeEnd,
    Vec2,
};
use vds_render::{render_page, vectorops, Viewport};

fn page_with(kind: NodeKind, f: impl FnOnce(&mut Node)) -> (Document, NodeId) {
    let mut d = Document::new("t");
    let page = d.add_page("p");
    d.get_mut(page).unwrap().kind = NodeKind::Page { background: Color::WHITE };
    let id = d.alloc_id();
    let mut n = Node::new(id, kind);
    f(&mut n);
    d.insert(page, n).unwrap();
    (d, page)
}

fn draw(d: &Document, page: NodeId) -> Pixmap {
    let mut pm = Pixmap::new(100, 100).unwrap();
    render_page(d, page, &Viewport::default(), &mut pm);
    pm
}

fn px(pm: &Pixmap, x: u32, y: u32) -> [u8; 3] {
    let c = pm.pixel(x, y).unwrap();
    [c.red(), c.green(), c.blue()]
}

fn line(start: StrokeEnd, end: StrokeEnd, paint: Paint) -> (Document, NodeId) {
    page_with(NodeKind::Line, |n| {
        n.transform = Affine::translate(20.0, 50.0);
        n.size = Vec2::new(60.0, 0.0);
        n.stroke = Stroke { paints: vec![paint], weight: 4.0, align: StrokeAlign::Center, miter_limit: 4.0, start, end, ..Default::default() };
    })
}

#[test]
fn marks_are_drawn_at_their_end() {
    let black = Paint::solid(Color::BLACK);
    let (d, p) = line(StrokeEnd::None, StrokeEnd::None, black.clone());
    let plain = draw(&d, p);
    assert_eq!(px(&plain, 70, 44), [255; 3]);
    for (end, x, y) in [(StrokeEnd::Triangle, 67, 45), (StrokeEnd::Circle, 80, 44), (StrokeEnd::Diamond, 80, 43), (StrokeEnd::Arrow, 70, 41)] {
        let (d, p) = line(StrokeEnd::None, end, black.clone());
        let pm = draw(&d, p);
        assert_eq!(px(&pm, x, y), [0; 3], "{end:?}");
        assert_eq!(px(&pm, 99 - x, y), [255; 3], "{end:?} is only at the end");
        let (d, p) = line(end, StrokeEnd::None, black.clone());
        assert_eq!(px(&draw(&d, p), 99 - x, y), [0; 3], "{end:?} at the start");
    }
    // the line does not stick out beside the tip
    let (d, p) = line(StrokeEnd::None, StrokeEnd::Triangle, black);
    assert_eq!(px(&draw(&d, p), 78, 48), [255; 3]);
}

#[test]
fn a_mark_and_its_line_are_one_shape() {
    let sheer = Paint { opacity: 0.5, ..Paint::solid(Color::BLACK) };
    for end in StrokeEnd::ALL {
        let (d, p) = line(end, end, sheer.clone());
        let pm = draw(&d, p);
        assert!(pm.pixels().iter().all(|c| c.red() >= 126), "{end:?} is painted twice somewhere");
        assert!((126..=129).contains(&px(&pm, 50, 50)[0]));
    }
}

#[test]
fn hostile_strokes_do_not_panic() {
    for weight in [0.0, -1.0, 1e-9, 1e4, 1e6, 1e9, f32::NAN, f32::INFINITY] {
        for w in [0.0, 1e-6, 60.0, f32::NAN, 1e20] {
            let s = Stroke { paints: vec![Paint { opacity: 0.5, ..Paint::solid(Color::BLACK) }], weight, start: StrokeEnd::Arrow, end: StrokeEnd::Circle, dashes: vec![2.0], ..Default::default() };
            let (d, p) = page_with(NodeKind::Line, |n| {
                n.size = Vec2::new(w, 0.0);
                n.stroke = s.clone();
            });
            draw(&d, p);
            let path = Path { cmds: vec![PathCmd::MoveTo(Vec2::ZERO), PathCmd::CubicTo(Vec2::new(w, w), Vec2::ZERO, Vec2::new(w, 0.0))], fill_rule: FillRule::NonZero };
            vectorops::mark_paths(&[path, Path::default()], &s);
        }
    }
}

/// Four pixels: red, green / blue, white, each `scale` pixels large.
fn picture(d: &mut Document, scale: u32) {
    let mut pm = Pixmap::new(2 * scale, 2 * scale).unwrap();
    let c = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255]];
    for (i, p) in pm.data_mut().chunks_mut(4).enumerate() {
        let (x, y) = (i as u32 % (2 * scale) / scale, i as u32 / (2 * scale) / scale);
        p.copy_from_slice(&c[(y * 2 + x) as usize]);
    }
    d.images.insert("i".into(), Arc::new(pm.encode_png().unwrap()));
}

fn shown(scale_mode: ImageScaleMode, props: ImageProps) -> Pixmap {
    let (mut d, p) = page_with(NodeKind::Rectangle, |n| {
        n.transform = Affine::translate(10.0, 10.0);
        n.size = Vec2::new(80.0, 80.0);
        n.fills = vec![Paint { kind: PaintKind::Image { image_ref: "i".into(), scale_mode, props }, ..Paint::solid(Color::BLACK) }];
    });
    picture(&mut d, 20);
    draw(&d, p)
}

const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];

#[test]
fn turns_crops_and_tiles() {
    let zero = ImageProps::default();
    let corners = |pm: &Pixmap| [px(pm, 15, 15), px(pm, 85, 15), px(pm, 15, 85), px(pm, 85, 85)];
    assert_eq!(corners(&shown(ImageScaleMode::Fill, zero)), [RED, GREEN, BLUE, [255; 3]]);
    let turned = ImageProps { turns: 1, ..zero };
    assert_eq!(corners(&shown(ImageScaleMode::Fill, turned)), [BLUE, RED, [255; 3], GREEN]);
    assert_eq!(corners(&shown(ImageScaleMode::Fit, ImageProps { turns: 3, ..zero })), [GREEN, [255; 3], RED, BLUE]);
    let part = ImageProps { crop: Some(Rect::new(0.5, 0.0, 0.5, 0.5)), ..zero };
    assert_eq!(corners(&shown(ImageScaleMode::Crop, part)), [GREEN; 4]);
    // a crop that is wider than the picture leaves the rest empty, and does not smear
    let wide = shown(ImageScaleMode::Crop, ImageProps { crop: Some(Rect::new(-0.5, 0.0, 2.0, 1.0)), ..zero });
    assert_eq!([px(&wide, 15, 15), px(&wide, 35, 15), px(&wide, 65, 15), px(&wide, 85, 15)], [[255; 3], RED, GREEN, [255; 3]]);
    assert_eq!(px(&wide, 35, 10), RED, "the edge that fits is sharp");
    let tiled = shown(ImageScaleMode::Tile, ImageProps { tile_scale: 0.5, ..zero });
    assert_eq!([px(&tiled, 14, 14), px(&tiled, 24, 14), px(&tiled, 34, 14), px(&tiled, 14, 34)], [RED, GREEN, RED, RED]);
}

#[test]
fn adjusted_pictures() {
    let grey = shown(ImageScaleMode::Fill, ImageProps { adjust: ImageAdjust { saturation: -1.0, ..Default::default() }, ..Default::default() });
    let [r, g, b] = px(&grey, 15, 15);
    assert!(r == g && g == b && r < 100);
    let plain = shown(ImageScaleMode::Fill, Default::default());
    assert_eq!(px(&plain, 15, 15), RED, "the cached picture itself is not changed");
}
